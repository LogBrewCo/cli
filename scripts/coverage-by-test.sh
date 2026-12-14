#!/usr/bin/env bash
# Measures the test suite for a test removal: the test count, the wall time of the test run
# (3 runs), and the line and branch coverage of non-test code for each test on its own.
#   bash scripts/coverage-by-test.sh OUTDIR
# Needs a nightly toolchain with llvm-tools (rustup component add llvm-tools --toolchain nightly).
# Then compare 2 checkouts, and list the lines that removed tests covered for cargo mutants:
#   python3 scripts/coverage_by_test.py compare BEFORE_OUTDIR AFTER_OUTDIR
#   python3 scripts/coverage_by_test.py lines BEFORE_OUTDIR CHECKOUT lines.diff TEST_NAME...
#   cargo mutants --in-diff lines.diff --all-features
# Run cargo mutants with the same lines.diff in both checkouts; mutants.out/caught.txt must match.
set -euo pipefail
out=$(mkdir -p "$1" && cd "$1" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
jobs=${COVERAGE_JOBS:-4}
cd "$root"
exes() { jq -r 'select(.reason=="compiler-artifact" and .profile.test==true and .executable!=null) | .executable'; }
now() { perl -MTime::HiRes=time -e 'printf "%.3f", time'; }

# Builds go to separate directories, so a plain build never reuses an instrumented binary.
export CARGO_TARGET_DIR=$target/coverage-by-test/plain
cargo test --quiet --locked --all-features --lib --tests --examples --no-run --message-format=json | exes >"$out/plain-exes"
: >"$out/timing"
for run in 1 2 3; do
  start=$(now)
  tr '\n' '\0' <"$out/plain-exes" | xargs -0 -n 1 -P 2 sh -c 'exec "$1" --quiet' sh >"$out/run-$run.log" 2>&1
  echo "$run $(echo "$(now) - $start" | bc)" >>"$out/timing"
done
grep -h '^test result' "$out/run-1.log" | awk '{p += $4; f += $6} END {print "passed", p, "failed", f}' >"$out/count"

export CARGO_TARGET_DIR=$target/coverage-by-test/coverage
tools=$(rustc +nightly --print sysroot)/lib/rustlib/$(rustc +nightly -vV | sed -n 's/^host: //p')/bin
# Instrumented build scripts and test listings write profiles that no test owns; keep them out of the checkout.
RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch --cap-lints warn" \
  LLVM_PROFILE_FILE="$out/unowned/%p-%m.profraw" cargo +nightly test --quiet --locked --all-features --lib --tests --examples --no-run --message-format=json | exes >"$out/exes"
# Tests start the CLI with a cleared environment, so a wrapper names each CLI profile after the
# test process that started it.
bin=$CARGO_TARGET_DIR/debug/logbrew real=$CARGO_TARGET_DIR/debug/logbrew.real
mv "$bin" "$real"
trap 'rm -f "$bin"; mv "$real" "$bin"' EXIT
printf '#!/bin/bash\nexport LLVM_PROFILE_FILE="%s/cli/%s/%%p-%%m.profraw"\nexec "%s" "$@"\n' "$out" "\$PPID" "$real" >"$bin"
chmod +x "$bin"
{ echo "$real"; awk '{print "-object"; print}' "$out/exes"; } >"$out/objects"
rm -rf "$out/profiles" "$out/cli" "$out/tests" && mkdir -p "$out/profiles" "$out/cli" "$out/tests"
while read -r exe; do
  LLVM_PROFILE_FILE="$out/unowned/%p-%m.profraw" "$exe" --list --format terse | sed -n 's/: test$//p' | sed "s|^|$exe	|"
done <"$out/exes" >"$out/test-list"

one() {
  exe=${1%%$'\t'*} name=${1#*$'\t'}
  id="$(basename "$exe" | sed 's/-[0-9a-f]*$//')__${name//::/__}"
  dir=$out/profiles/$id status=0
  mkdir -p "$dir"
  start=$(now)
  LLVM_PROFILE_FILE="$dir/%p-%m.profraw" "$exe" --exact "$name" --test-threads 1 --quiet >"$dir/log" 2>&1 &
  pid=$!
  wait "$pid" || status=$?
  seconds=$(echo "$(now) - $start" | bc)
  if [[ -d "$out/cli/$pid" ]]; then mv "$out/cli/$pid"/*.profraw "$dir"/ 2>/dev/null || true; rm -rf "$out/cli/$pid"; fi
  "$tools/llvm-profdata" merge -sparse "$dir"/*.profraw -o "$dir/profdata"
  objects=()
  while read -r object; do objects+=("$object"); done <"$out/objects"
  "$tools/llvm-cov" export -format=lcov -instr-profile "$dir/profdata" \
    -ignore-filename-regex='(\.cargo/registry|/rustc/|/lib/rustlib/|/tests/)' "${objects[@]}" >"$dir/lcov"
  python3 -I "$root/scripts/coverage_by_test.py" reduce "$dir/lcov" "$out/tests/$id.json" "$exe" "$name" "$status" "$seconds"
  rm -f "$dir"/*.profraw "$dir/lcov"
}
export -f one now
export out tools root
tr '\n' '\0' <"$out/test-list" | xargs -0 -n 1 -P "$jobs" bash -c 'one "$1"' sh
find "$out/profiles" -name profdata >"$out/profdata-list"
"$tools/llvm-profdata" merge -sparse -f "$out/profdata-list" -o "$out/all.profdata"
objects=()
while read -r object; do objects+=("$object"); done <"$out/objects"
"$tools/llvm-cov" report -summary-only -instr-profile "$out/all.profdata" \
  -ignore-filename-regex='(\.cargo/registry|/rustc/|/lib/rustlib/|/tests/)' "${objects[@]}" | tail -n 1 >"$out/total"
rm -rf "$out/profiles" "$out/cli" "$out/unowned"
