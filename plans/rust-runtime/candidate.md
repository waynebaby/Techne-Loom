# Rust runtime candidate: build, test, and rollback

This page documents the isolated Rust candidate path currently present on `feature/rust-runtime`. A candidate build is a review artifact. It does not mean the Rust runtime is published, supported on all eight RIDs, or part of the active release set.

简体中文版本：[candidate.zh-CN.md](candidate.zh-CN.md).

## Candidate identity and version

The candidate package IDs are `Techne.Loom.Runtime.Rust.<rid>`:

| RID | Rust target |
|---|---|
| `win-x64` | `x86_64-pc-windows-msvc` |
| `win-arm64` | `aarch64-pc-windows-msvc` |
| `linux-x64` | `x86_64-unknown-linux-gnu` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` |
| `linux-musl-x64` | `x86_64-unknown-linux-musl` |
| `linux-musl-arm64` | `aarch64-unknown-linux-musl` |
| `osx-x64` | `x86_64-apple-darwin` |
| `osx-arm64` | `aarch64-apple-darwin` |

The candidate CI resolves one beta version with `scripts/ResolveSharedPackageVersion.py --release-set-file release-set.json --channel beta --include-rust-candidate`. The option includes the eight Rust IDs in the high-water check; it does not change `release-set.json`. The candidate manifest identifies implementation `rust`, Lua 5.4.9, ABI 1, and `candidate-v1` CLI/workflow contract labels.

The separate `publish-development.yml` and `publish-main.yml` workflows still use the active nine-package closure: eight .NET RID packages and `Techne.Loom.Abstractions`. The Rust CI builds eight Rust packages and checks them together with the eight existing .NET packages and Abstractions as a 17-package candidate set. It uploads short-lived CI artifacts and contains no NuGet or GitHub release publishing step.

A recorded candidate CI run at commit `a7a2b870` completed all 19 jobs successfully: [GitHub Actions run 52237776615](https://github.com/waynebaby/Techne-Loom/actions/runs/52237776615). The run includes the 17-package closure and native guide/runtime smoke on all eight RIDs. This is evidence for that exact commit and matrix; it does not close the broader parity or release gates below.

## Build

The workspace pins Rust 1.90.0 in `src/rust/rust-toolchain.toml`. Cargo dependencies and vendored Lua 5.4.9 are pinned in `src/rust/Cargo.lock`; the engine uses mlua 0.12.3 with `lua54` and `vendored`.

For local Linux x64 development:

```sh
export LOOM_PACKAGE_VERSION="$(python3 scripts/ResolveSharedPackageVersion.py --release-set-file release-set.json --channel beta --include-rust-candidate)"
cd src/rust
cargo +1.90.0 build --release --workspace --locked
cargo +1.90.0 test --workspace --locked
cargo +1.90.0 fmt --all -- --check
cargo +1.90.0 clippy --workspace --all-targets --locked -- -D warnings
cd ../..
python3 plans/rust-runtime/validate-rust-notices.py
```

The CI matrix uses native Windows, Linux, and macOS runners for the eight target triples above. Linux musl jobs install musl tools and run the extracted apphost in Alpine. Cross-target build success alone is not target-host evidence.

To package one already-built apphost locally, use a new empty output directory and an exact candidate version:

```sh
python3 scripts/RustCandidate.py pack linux-x64 "$LOOM_PACKAGE_VERSION" src/rust/target/release/loom /tmp/loom-rust-candidate
```

Replace the example version and target binary with the version and binary produced by the candidate build. Windows uses `loom.exe`. The pack command refuses to overwrite an existing package. It creates a NuGet-format `.nupkg` and a base64 SHA-512 sidecar.

## Validate, extract, and test

The closure validator requires all 17 exact-version packages and checks package identity, Rust metadata, and each package SHA-512 sidecar. It expects the eight .NET candidate packages, the eight Rust candidate packages, and Abstractions in the same directory:

```sh
python3 scripts/RustCandidate.py validate "$LOOM_PACKAGE_VERSION" /path/to/17-package-candidate
```

After the validator succeeds, extract a Rust package into an isolated directory. The CI performs this step with Python's zipfile module, then invokes `loom --guide` and `tests/rust/runtime_smoke.py` on each extracted apphost. That smoke covers Lua Build, compile, run, external wait, valid resume, stale/duplicate resume refusal, status, and a false pass result. It does not establish feature parity with the .NET runtime.

The shared-engine CI also runs Rust formatting, workspace tests, Clippy, the third-party notice check, and the .NET C ABI smoke. On Linux x64 the .NET smoke needs the freshly built native library:

```sh
cd src/rust
cargo +1.90.0 build --release --workspace --locked
cd ../..
LD_LIBRARY_PATH="$PWD/src/rust/target/release" dotnet run --project tests/rust/LuaInteropSmoke/LuaInteropSmoke.csproj -c Release
```

CI runs selected .NET router, Lua host, and builder-route tests. The Rust apphost smoke is a prototype check, not the complete D01–D03/S/W/X conformance suite.

[Run 52242681208 at 647782cd](https://github.com/waynebaby/Techne-Loom/actions/runs/52242681208) passed all 11 jobs. Each RID job built both packages and ran their extracted apphosts, including AO and SO Lua Edit and Verify with the .NET apphost's bundled engine. Alpine builds the dynamic library inside a native musl container. Linux x64 exercised side-by-side acquisition and rollback. The aggregate job verified all 17 packages.

For an isolated feed, supply a base64 SHA-512 pin from a trusted build record. The cache separates implementations, RIDs, versions and digests and rechecks cached files before reuse. CI sidecars generated by the same build check transport integrity only.

```sh
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" rust linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$RUST_PIN"
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" dotnet linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$DOTNET_PIN"
```

## Licensing and package contents

The repository root `LICENSE` is the MIT license and is included in each Rust candidate package. The packer also includes the locked `Cargo.lock`, `src/rust/THIRD-PARTY-NOTICES.md`, and a generated SPDX 2.3 JSON file per package. The notice file records the locked crate inventory and PUC-Rio Lua 5.4.9 attribution. The notices validator checks the notice inventory against the lock.

These files are candidate evidence, not the completed release license gate. The generated SPDX records package identities and lock checksums but leaves third-party `licenseDeclared` and `licenseConcluded` fields as `NOASSERTION`. No final per-artifact license reconciliation, vulnerability scan, signed provenance, or legal approval is claimed here. See [the dependency assessment](open-source-dependency-assessment.md) and [the Rust notices](../../src/rust/THIRD-PARTY-NOTICES.md).

## Rollback

Current Rust candidates are isolated CI artifacts, not published packages and not selected by the active package resolver. A failed candidate does not replace an installed .NET package or update a user lock. Keep the exact candidate version and CI artifact together for review; rerun into a fresh output directory rather than overwriting a package.

If an approved future release publishes Rust packages, rollback must use a previously published exact version and its package hash from the same source. Restore the prior runtime selection or package lock as one reviewed change, and verify the selected package identity, version, RID, and hash. Do not use `latest`, mix a NuGet hash with a GitHub fallback artifact, or delete/rewrite an already-published package. No production Rust rollback procedure has been exercised yet.

## Remaining release gaps

- At 3e94ddc9 all eight RIDs passed native Rust extraction, fan-out, MCP and two-version isolation exercises. Both versions used the same source. An upgrade and rollback using historical releases remains open.
- The active `release-set.json`, acquisition/cache selectors, package indexes, skill locks, and publication workflows still define the nine-package .NET set.
- D01–D03 shared vectors now run in the Rust integration test and .NET LuaInteropSmoke; broader workflow, CLI, MCP, Ask, recovery, and cross-runtime conformance remains open.
- The current Rust CLI/workflow implementation is a prototype. The candidate smoke is not evidence of complete AO/SO or .NET workflow behavior parity.
- Release approval still requires eight target-host package runs, exact 17-package closure evidence, upgrade/rollback exercises, package provenance, and per-artifact dependency, license, notice, SBOM, and security reconciliation.

Use this page with [the conformance plan](../rust-runtime-conformance-plan.md). Current candidate CI is defined in [rust-runtime-ci.yml](../../.github/workflows/rust-runtime-ci.yml).

