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

Candidate CI resolves one beta version with `scripts/ResolveSharedPackageVersion.py --release-set-file release-set.json --channel beta --include-rust-candidate`. The eight Rust IDs take part in the high-water check. The Rust manifest declares Lua 5.4.9, ABI 1, workflow contract `candidate-v1` and CLI contract `candidate-v2`. The [shared CLI baseline](cli-parity.md) documents both hosts.

The restored `development` release line publishes eight .NET RID packages and `Techne.Loom.Abstractions`. The isolated branch retains the dual-platform beta workflow. Its Rust Runtime CI verifies eight additional Rust packages at the same version, producing 17 short-lived artifacts for review with no NuGet publication or GitHub Release.

The workflow defines a 17-package closure check and native package extraction/smoke steps for each RID. This page does not report a pass for the current tree; any run result must be checked against its exact commit and matrix before being cited as evidence.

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

After the validator succeeds, extract a Rust package into an isolated directory. The workflow extracts each package with Python's zipfile module and invokes `loom --guide` and the apphost smoke scripts. `runtime_smoke.py` checks Lua Build, compile, run, external wait, valid resume, stale/duplicate resume refusal, status, false pass handling, embedded workflow events, the `.events.jsonl` projection, and audit retry behavior. Other smoke scripts cover loopback Ask including file/audio attachments, offline Ask, fan-out, and MCP. These focused checks do not establish complete feature or state parity with .NET.

The workflow also defines Rust formatting, workspace tests, Clippy, the third-party notice check, and the .NET C ABI smoke. On Linux x64 the .NET smoke uses the freshly built native library:

```sh
cd src/rust
cargo +1.90.0 build --release --workspace --locked
cd ../..
LD_LIBRARY_PATH="$PWD/src/rust/target/release" dotnet run --project tests/rust/LuaInteropSmoke/LuaInteropSmoke.csproj -c Release
```

The workflow runs selected .NET router, Lua host, and builder-route tests. `compare_mcp.py` compares the captured X04/X05 initialization and eight-tool schemas, checks common argument constraints, and compares X02 invalid-call protocol outcomes. This is bounded MCP surface evidence; it does not cover every tool behavior or establish broad cross-runtime parity. The Rust apphost smokes are not the complete D01–D03/S/W/X conformance suite.

The workflow builds Rust and .NET packages at the resolved candidate version, runs their extracted apphosts, and checks AO/SO Lua Edit and Verify through the .NET apphost's bundled engine. The Alpine path builds the dynamic library in a native musl container. Linux x64 additionally defines side-by-side acquisition, rollback, and historical .NET workflow recovery steps. The aggregate job validates the 17-package closure. These are configured checks; their results are specific to an observed run and commit.

For an isolated feed, supply a base64 SHA-512 pin from a trusted build record. The cache separates implementations, RIDs, versions and digests and rechecks cached files before reuse. CI sidecars generated by the same build check transport integrity only.

```sh
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" rust linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$RUST_PIN"
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" dotnet linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$DOTNET_PIN"
```

## Licensing and package contents

The repository root `LICENSE` is the MIT license and is included in each Rust candidate package. Each Rust package also includes the locked `Cargo.lock`, `THIRD-PARTY-NOTICES.md`, the collected `THIRD-PARTY-LICENSES.txt` texts, and a RID-specific SPDX 2.3 file. The .NET runtime pack path stages the same Rust notice/license/lock files and generates a managed SBOM from the self-contained bundle and resolved .NET dependency graph. The Abstractions SDK package is checked separately: its project has no `PackageReference`, and candidate evidence generation fails closed if its nuspec declares a dependency. The notice validator checks the Rust notice inventory against the lock.

The Rust SPDX files use the pinned crates' declared license expressions from the notice inventory and include package checksums; third-party `licenseConcluded` remains `NOASSERTION`. The managed SBOM also retains `NOASSERTION` where bundled .NET components do not provide a license conclusion. The notice for `mlua-sys` uses the upstream MIT license from the matching `mlua` commit. Both source archives identify that revision. These are candidate evidence, not completed per-artifact legal reconciliation, vulnerability review, signed provenance, or release approval. See [the dependency assessment](open-source-dependency-assessment.md), [the Rust notices](../../src/rust/THIRD-PARTY-NOTICES.md), and [the collected license texts](../../src/rust/THIRD-PARTY-LICENSES.txt).

## Rollback

Keep the exact candidate version and feed together. To select these artifacts, use an isolated cache, a local feed and the matching version. A fresh beta session can prefer Rust where available. Keep existing workflows bound to their original implementation and version. A failed candidate must leave the installed .NET package and existing locks intact.

The workflow's rollback rehearsal checks out Rust source commit `1517f1e26d3b898caea7d94f3a2c93b2dbfc70c6`, builds it separately, and packages that build at the synthetic version `0.0.0-beta`. On Linux x64 it checks exact package selection and switches between the prior and candidate apphosts; the native rollback smoke also receives both apphosts in the RID job. This is a pinned-source rollback rehearsal, not a rollback to a previously published Rust package or historical released version. The Linux x64 workflow also invokes `historical_smoke.py`, which obtains the exact SO runtime version from the repository skill lock, verifies its NuGet registration SHA-512, and tests workflow ownership/recovery across the candidate switch. A production package rollback remains unexercised.

## Reproducing the paired traces

Run the following from the repository root with absolute paths to two native apphosts and a fresh output directory.

```sh
python3 plans/rust-runtime/compare_installed_cli.py "$DOTNET_LOOM" "$RUST_LOOM" "$LOOM_PACKAGE_VERSION"
python3 plans/rust-runtime/compare_workflows.py --dotnet-apphost "$DOTNET_LOOM" --rust-apphost "$RUST_LOOM" --artifacts "$OUTPUT"
python3 plans/rust-runtime/compare_subtitle.py --dotnet-apphost "$DOTNET_LOOM" --rust-apphost "$RUST_LOOM" --artifacts "$OUTPUT/subtitle"
python3 plans/rust-runtime/compare_enhancement.py --dotnet-apphost "$DOTNET_LOOM" --rust-apphost "$RUST_LOOM" --artifacts "$OUTPUT/enhancement"
```

The runner uses .NET C# predicates and equivalent Rust Lua predicates. Each operation starts a new process. It compares status, node, context, stable wait identities by branch, cancellation reasons and transition outcomes. It checks the native execution journal, SO history and audit snapshots and AO event records against their canonical workflows. The common report is `comparison.json`. CI requires an index for all 17 registered cases in `runtime-regression/index.json`. The separate `package-evidence` artifact includes 17 SPDX documents and their package digests.

## Remaining release gaps

- Native package extraction and the fan-out, MCP, and two-apphost isolation smokes are defined for the RID matrix. The Linux x64 package rollback pair uses the pinned prior source commit above with synthetic version `0.0.0-beta`; both source versions are distinct. No released Rust package upgrade/downgrade is tested.
- Promotion of the dual-platform candidate requires separate approval. The currently published .NET-only development release does not carry these CLI changes.
- The cases cover selected workflow paths and shared CLI flags. They do not prove identical raw event formats, scheduler behavior under contention, full Ask browser behavior or support for .NET-only authoring tools.
- The current Rust CLI/workflow implementation is a prototype. The candidate smoke is not evidence of complete AO/SO or .NET workflow behavior parity.
- Release approval still requires verified target-host run evidence, exact 17-package closure evidence for the proposed release, a released-version upgrade/rollback exercise, package provenance, and final per-artifact dependency, license, notice, SBOM, and security reconciliation.

Use this page with [the conformance plan](../rust-runtime-conformance-plan.md). Current candidate CI is defined in [rust-runtime-ci.yml](../../.github/workflows/rust-runtime-ci.yml).
