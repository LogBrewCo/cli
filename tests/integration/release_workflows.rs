const RELEASE: &str = include_str!("../../.github/workflows/release.yml");
const CRATES: &str = include_str!("../../.github/workflows/publish-crates.yml");
const NPM: &str = include_str!("../../.github/workflows/publish-npm-trusted.yml");
const HOMEBREW: &str = include_str!("../../.github/workflows/publish-homebrew-tap.yml");
const DOCKER: &str = include_str!("../../.github/workflows/publish-docker-hub.yml");
const SNAP: &str = include_str!("../../.github/workflows/publish-snap-store.yml");
const SNAP_MANIFEST: &str = include_str!("../../snap/snapcraft.yaml");
const DOCKER_README: &str = include_str!("../../docker/README.md");
const PUBLISH_BOUNDARY: &str = include_str!("../../scripts/validate-publish-boundary.sh");
const CARGO: &str = include_str!("../../Cargo.toml");
const DIST: &str = include_str!("../../dist-workspace.toml");
const NPM_PACKAGE: &str = include_str!("../../npm/package.json");
const NPM_PACKAGES: &str = include_str!("../../scripts/npm-packages.sh");
const PREFLIGHT: &str = include_str!("../../scripts/release-preflight.sh");

fn ordered(text: &str, values: &[&str]) -> bool {
    values
        .iter()
        .try_fold(text, |remaining, value| {
            remaining.split_once(value).map(|(_, tail)| tail)
        })
        .is_some()
}

#[test]
fn ordering_requires_distinct_sequential_matches() {
    for (text, values, expected) in [
        ("first second", ["first", "second"], true),
        ("second first", ["first", "second"], false),
        ("first", ["first", "second"], false),
        ("first", ["first", "first"], false),
        ("first first", ["first", "first"], true),
    ] {
        assert_eq!(
            ordered(text, &values),
            expected,
            "incorrect ordering: {text}"
        );
    }
}

#[test]
fn release_workflows_prebuild_publish_and_recover_safely() -> crate::TestResult {
    for required in [
        "workflow_dispatch:",
        "publishing: ${{ github.event_name == 'push' }}",
        "[[ \"$GITHUB_REF\" == \"refs/heads/main\" ]]",
        "--workflow release.yml",
        "--event workflow_dispatch",
        "--branch main",
        "--commit \"$GITHUB_SHA\"",
        "--status success",
        "if: ${{ github.event_name == 'workflow_dispatch' && inputs.release_tag == '' && github.ref == 'refs/heads/main' }}",
        "runner: windows-2025\n            linker: lld-link",
        "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER: ${{ matrix.linker }}",
        "run-id: ${{ steps.prebuild.outputs.run-id }}",
        "pattern: artifacts-build-*",
        "name: Prepare and audit Homebrew formula",
        "ruby scripts/prepare-homebrew-formula.rb target/distrib/logbrew.rb \"$version\"",
        "brew audit --fix --strict --formula logbrew-release-verifier/formula/logbrew || true",
        "brew audit --strict --formula logbrew-release-verifier/formula/logbrew",
        "inputs.release_tag != '' && inputs.artifacts_run_id != ''",
        "artifacts_run_id: ${{ inputs.artifacts_run_id || needs.plan.outputs.prebuild-run-id }}",
        "gh release create \"$GITHUB_REF_NAME\" --target \"$GITHUB_SHA\"",
        "Verify public shell installation",
        "cmp \"$installer\" target/distrib/logbrew-cli-installer.sh",
        "bash scripts/npm-packages.sh \"$version\" target/npm \"${binaries[@]}\"",
        "name: npm-packages\n          path: target/npm/*.tgz",
    ] {
        assert!(RELEASE.contains(required), "missing {required}");
    }
    assert!(
        !RELEASE.contains("rust-cache"),
        "release builds must not restore a cache"
    );
    assert!(ordered(
        RELEASE,
        &[
            "  plan:\n    runs-on: ubuntu-22.04\n    permissions:",
            "      id-token: write\n      attestations: write\n",
            "-name '*-dist-manifest.json' -delete",
            "uses: actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8 # v4.2.2",
            "subject-path: target/distrib/*",
            "BUNDLE_PATH: ${{ steps.attest.outputs.bundle-path }}",
            "for asset in target/distrib/*; do",
            "gh attestation verify \"$asset\" --repo \"$GITHUB_REPOSITORY\" --bundle \"$bundle\" --source-digest \"$GITHUB_SHA\"",
            "cp \"$bundle\" target/distrib/logbrew-cli.intoto.jsonl",
            "gh release create \"$GITHUB_REF_NAME\"",
        ]
    ));
    assert_eq!(RELEASE.matches("id-token: write").count(), 2);
    assert_eq!(RELEASE.matches("attestations: write").count(), 1);
    assert_eq!(RELEASE.matches("contents: write").count(), 1);
    assert_eq!(RELEASE.matches("refs/heads/main' }}").count(), 2);
    assert_eq!(RELEASE.matches("artifacts_run_id:").count(), 3);
    assert!(!RELEASE.contains("\n  host:\n"));
    assert!(!RELEASE.contains("fromJson(steps.host.outputs.manifest)"));
    let targets = DIST
        .lines()
        .find(|line| line.starts_with("targets = "))
        .ok_or("distribution targets missing")?;
    for target in targets.split('"').skip(1).step_by(2) {
        assert!(RELEASE.contains(target), "missing {target}");
    }
    assert!(DIST.contains("allow-dirty = [\"ci\"]") && !DIST.contains("pr-run-mode"));
    assert!(
        ![
            "--print=linkage",
            "submodules: recursive",
            "Install dependencies"
        ]
        .iter()
        .any(|value| RELEASE.contains(value))
    );

    Ok(())
}

#[test]
fn publication_requires_verified_source_and_single_upload() {
    for required in [
        "actions: read",
        "--workflow release.yml",
        "--event workflow_dispatch",
        "--branch main",
        "--commit \"$GITHUB_SHA\"",
        "--status success",
        "uses: rust-lang/crates-io-auth-action@3268eb413133e2960fa4ae0e963ca76380c54cd9 # v1.0.6",
        "cargo publish --locked --no-verify",
    ] {
        assert!(CRATES.contains(required), "missing {required}");
    }
    assert!(!CRATES.contains("cargo build") && !CRATES.contains("windows-release-build"));
    assert_eq!(CRATES.matches("cargo publish").count(), 1);
    for source in [NPM, HOMEBREW] {
        for required in [
            "workflow_call:",
            "actions: read",
            "release_tag:",
            "--repo \"$GITHUB_REPOSITORY\"",
            ".headSha == $target",
            "run-id: ${{ inputs.artifacts_run_id }}",
        ] {
            assert!(
                source.contains(required) || PUBLISH_BOUNDARY.contains(required),
                "missing {required}"
            );
        }
        assert!(source.contains("validate-publish-boundary.sh"));
    }
    assert_eq!(PUBLISH_BOUNDARY.matches("|| exit 1").count(), 5);
    assert!(HOMEBREW.contains("pattern: artifacts-build-global"));
    assert!(NPM.contains("name: npm-packages") && !NPM.contains("artifacts-build-global"));
    assert_eq!(
        NPM.matches("npm publish --access public \"./$tarball\"")
            .count(),
        1
    );
    assert!(NPM.contains("(has(\"scripts\") | not)"));
    assert!(NPM.contains("[[ \"$published\" == \"$integrity\" ]] || exit 1"));
    assert!(!NPM.contains("npm install --global"));
    assert!(!NPM.contains("  workflow_dispatch:"));

    for required in [
        "  workflow_dispatch:",
        "permissions:\n  actions: read\n  contents: read",
        "  publish:\n    runs-on: ubuntu-latest\n    environment: release",
        "persist-credentials: false",
        "persist-credentials: true",
        "token: ${{ secrets.HOMEBREW_TAP_TOKEN }}",
        "path: tap/Formula/",
        "($formulae | length == 1)",
        "mapfile -t formulae < <(find Formula -maxdepth 1 -name '*.rb' -print)",
        "set -euo pipefail",
    ] {
        assert!(HOMEBREW.contains(required), "missing {required}");
    }
    assert_eq!(HOMEBREW.matches("environment: release").count(), 1);
    assert_eq!(DOCKER.matches("environment: release").count(), 1);
    assert!(ordered(
        DOCKER,
        &[
            "  image:",
            "  publish:",
            "    environment: release",
            "docker login",
            "scripts/sync-docker-hub-metadata.sh",
            "docker/README.md",
        ]
    ));
    assert_eq!(SNAP.matches("environment: release").count(), 1);
    for secret_pass in [
        "HOMEBREW_TAP_TOKEN: ${{ secrets.HOMEBREW_TAP_TOKEN }}",
        "DOCKERHUB_USERNAME: ${{ secrets.DOCKERHUB_USERNAME }}",
        "DOCKERHUB_TOKEN: ${{ secrets.DOCKERHUB_TOKEN }}",
        "SNAPCRAFT_STORE_CREDENTIALS: ${{ secrets.SNAPCRAFT_STORE_CREDENTIALS }}",
    ] {
        assert!(RELEASE.contains(secret_pass), "missing {secret_pass}");
    }
    assert!(ordered(
        SNAP,
        &[
            "  snap:",
            "uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2",
            "  publish:",
            "    needs: snap",
            "    if: ${{ inputs.publish }}",
            "    runs-on: ubuntu-24.04",
            "    environment: release",
            "uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2",
            "snapcraft upload --release=stable",
            "snapcraft upload-metadata --force",
        ]
    ));
    for required in [
        "publish-homebrew-tap.yml",
        "publish-docker-hub.yml",
        "publish-snap-store.yml",
        "environment: release",
        "environments/release",
    ] {
        assert!(PREFLIGHT.contains(required), "preflight misses {required}");
    }
    assert!(
        ordered(
            HOMEBREW,
            &[
                "git add Formula/logbrew.rb",
                "git commit -m \"logbrew ${expected_version}\"",
                "validate-publish-boundary.sh",
                "git push",
            ],
        ),
        "formula commit, validation and push must remain ordered"
    );
    assert_eq!(HOMEBREW.matches("secrets.HOMEBREW_TAP_TOKEN").count(), 1);
    assert_eq!(
        HOMEBREW
            .matches("uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1")
            .count(),
        2
    );
    assert!(!HOMEBREW.contains("\n          brew ") && !HOMEBREW.contains("\n          ruby "));
    assert!(!HOMEBREW.contains("for release in $(") && !HOMEBREW.contains("echo \"$PLAN\""));
    for source in [RELEASE, CRATES, NPM, HOMEBREW, DOCKER, SNAP] {
        assert!(!source.contains("pull_request_target") && !source.contains("schedule:"));
    }
}

#[test]
fn npm_release_publishes_script_free_platform_packages_first() -> crate::TestResult {
    let manifest: serde_json::Value = serde_json::from_str(NPM_PACKAGE)?;
    assert_eq!(manifest["name"], "logbrew-cli");
    assert_eq!(
        manifest["bin"],
        serde_json::json!({"logbrew": "bin/logbrew.js"})
    );
    assert!(manifest.get("scripts").is_none());
    let platforms = manifest["optionalDependencies"]
        .as_object()
        .ok_or("optional dependencies missing")?
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(platforms.len(), 5);
    let mut publish_order = platforms.clone();
    publish_order.push("logbrew-cli; do");
    assert!(
        ordered(NPM, &publish_order),
        "platform packages must publish first"
    );
    for platform in platforms {
        let suffix = platform
            .strip_prefix("@logbrew/cli-")
            .ok_or("unexpected platform package scope")?;
        let (os, cpu) = suffix
            .split_once('-')
            .ok_or("unexpected platform package")?;
        assert!(
            NPM_PACKAGES.contains(&format!("os={os} cpu={cpu} ;;")),
            "packer misses {platform}"
        );
        assert!(PREFLIGHT.contains(platform), "preflight misses {platform}");
    }
    assert!(!DIST.contains("\"npm\""));
    Ok(())
}

#[test]
fn published_manifests_link_the_website() -> crate::TestResult {
    let manifest: serde_json::Value = serde_json::from_str(NPM_PACKAGE)?;
    assert_eq!(manifest["homepage"], "https://logbrew.co");
    assert!(
        NPM_PACKAGES.contains("homepage: \"https://logbrew.co\","),
        "platform packages must link the website"
    );
    for line in [
        "homepage = \"https://logbrew.co\"",
        "documentation = \"https://docs.logbrew.co/guides/cli\"",
    ] {
        assert!(
            CARGO.lines().any(|entry| entry == line),
            "Cargo.toml misses {line}"
        );
    }
    for line in [
        "icon: snap/gui/icon.png",
        "website: https://logbrew.co",
        "source-code: https://github.com/LogBrewCo/cli",
        "issues: https://github.com/LogBrewCo/cli/issues",
        "contact: https://github.com/LogBrewCo/cli/issues",
    ] {
        assert!(
            SNAP_MANIFEST.lines().any(|entry| entry == line),
            "snap/snapcraft.yaml misses {line}"
        );
    }
    for required in [
        "logbrew local",
        "logbrew mcp serve",
        "https://logbrew.co/mcp",
    ] {
        assert!(
            SNAP_MANIFEST.contains(required),
            "snap/snapcraft.yaml misses {required}"
        );
        assert!(
            DOCKER_README.contains(required),
            "docker/README.md misses {required}"
        );
    }
    assert!(
        !DOCKER_README.is_empty() && DOCKER_README.len() <= 25_000,
        "docker/README.md must stay within Docker Hub's 25000 byte limit"
    );
    Ok(())
}
