"""Per-test coverage helpers for scripts/coverage-by-test.sh.

  coverage_by_test.py reduce LCOV OUT.json EXE NAME STATUS SECONDS
      Keeps the covered lines and branch outcomes of non-test code from one test's lcov export.
  coverage_by_test.py compare BEFORE_OUTDIR AFTER_OUTDIR
      Prints the coverage totals and every line or branch outcome only BEFORE covers.
  coverage_by_test.py redundant OUTDIR
      Lists tests whose lines and branch outcomes other tests also cover, slowest first.
  coverage_by_test.py lines OUTDIR CHECKOUT OUT.diff TEST_NAME...
      Writes a diff that marks the lines the named tests cover, for cargo mutants --in-diff.
"""

import collections
import glob
import json
import os
import re
import sys


def test_module_ranges(path):
    """Returns the line ranges of #[cfg(test)] modules, which are test code."""
    try:
        lines = open(path, encoding="utf-8").read().split("\n")
    except OSError:
        return []
    ranges, i = [], 0
    while i < len(lines) - 1:
        if lines[i].strip() == "#[cfg(test)]" and re.match(r"\s*(pub(\(crate\))? )?mod \w+ \{", lines[i + 1]):
            depth = 0
            for j in range(i + 1, len(lines)):
                depth += lines[j].count("{") - lines[j].count("}")
                if depth == 0:
                    ranges.append((i + 1, j + 1))
                    i = j
                    break
        i += 1
    return ranges


def reduce(lcov, target, exe, name, status, seconds):
    lines, branches = set(), set()
    rel, skip = "", []
    for raw in open(lcov, encoding="utf-8"):
        line = raw.rstrip("\n")
        if line.startswith("SF:"):
            rel = "src/" + line[3:].split("/src/", 1)[-1]
            skip = test_module_ranges(line[3:])
        elif line.startswith(("DA:", "BRDA:")):
            fields = line.split(":", 1)[1].split(",")
            number = int(fields[0])
            if any(a <= number <= b for a, b in skip):
                continue
            if line.startswith("DA:") and int(fields[1]) > 0:
                lines.add(f"{rel}:{number}")
            if line.startswith("BRDA:") and fields[3] not in ("-", "0"):
                branches.add(f"{rel}:{number}:{fields[1]}:{fields[2]}")
    record = {"exe": os.path.basename(exe), "name": name, "status": int(status),
              "seconds": float(seconds), "lines": sorted(lines), "branches": sorted(branches)}
    json.dump(record, open(target, "w", encoding="utf-8"))


def load(outdir):
    tests = {}
    for path in glob.glob(os.path.join(outdir, "tests", "*.json")):
        data = json.load(open(path, encoding="utf-8"))
        data["lines"], data["branches"] = set(data["lines"]), set(data["branches"])
        tests[f"{data['exe'].rsplit('-', 1)[0]}::{data['name']}"] = data
    return tests


def covered(tests, kind):
    return set().union(*(test[kind] for test in tests.values())) if tests else set()


def compare(before_dir, after_dir):
    before, after = load(before_dir), load(after_dir)
    for label, tests in (("before", before), ("after", after)):
        failed = sum(1 for test in tests.values() if test["status"] != 0)
        seconds = sum(test["seconds"] for test in tests.values())
        print(f"{label}: {len(tests)} tests, {failed} failed alone, {seconds:.1f} test seconds, "
              f"{len(covered(tests, 'lines'))} lines, {len(covered(tests, 'branches'))} branch outcomes")
    for kind in ("lines", "branches"):
        lost = sorted(covered(before, kind) - covered(after, kind))
        print(f"{kind} only before covers: {len(lost)}")
        for key in lost:
            owners = sorted(name for name, test in before.items() if key in test[kind])
            print(f"  {key} <- {', '.join(owners)}")
    print("removed tests:")
    for name in sorted(set(before) - set(after)):
        print(f"  {name}")


def redundant(outdir):
    tests = load(outdir)
    counts = {kind: collections.Counter() for kind in ("lines", "branches")}
    for test in tests.values():
        for kind, counter in counts.items():
            counter.update(test[kind])
    for name in sorted(tests, key=lambda name: -tests[name]["seconds"]):
        test = tests[name]
        if all(counts[kind][key] >= 2 for kind in counts for key in test[kind]):
            for kind, counter in counts.items():
                counter.subtract(test[kind])
            print(f"{test['seconds']:.2f}s {len(test['lines'])} lines {name}")


def lines(outdir, checkout, target, names):
    marked, found = collections.defaultdict(set), set()
    for test in load(outdir).values():
        if test["name"].rsplit("::", 1)[-1] in names:
            found.add(test["name"].rsplit("::", 1)[-1])
            for key in test["lines"]:
                path, number = key.rsplit(":", 1)
                marked[path].add(int(number))
    if names - found:
        sys.exit(f"no coverage for: {sorted(names - found)}")
    out = []
    for path in sorted(marked):
        source = open(os.path.join(checkout, path), encoding="utf-8").read().split("\n")
        out += [f"--- a/{path}", f"+++ b/{path}"]
        run = []
        for number in sorted(marked[path]) + [None]:
            if run and (number is None or number != run[-1] + 1):
                out.append(f"@@ -{run[0] - 1},0 +{run[0]},{len(run)} @@")
                out += ["+" + source[n - 1] for n in run]
                run = []
            if number is not None:
                run.append(number)
    open(target, "w", encoding="utf-8").write("\n".join(out) + "\n")
    print(f"{sum(len(v) for v in marked.values())} lines in {len(marked)} files")


if __name__ == "__main__":
    command, args = sys.argv[1], sys.argv[2:]
    if command == "reduce":
        reduce(*args)
    elif command == "compare":
        compare(*args)
    elif command == "redundant":
        redundant(*args)
    elif command == "lines":
        lines(args[0], args[1], args[2], set(args[3:]))
    else:
        sys.exit(__doc__)
