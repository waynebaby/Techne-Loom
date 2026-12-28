# Open-source dependency and license assessment

Status: R01.5 static assessment; no new dependency has been approved or added.

Reviewed: 2026-12-26. Registry metadata is a screening snapshot only. Before lockfile creation and before packaging, regenerate a complete dependency inventory from exact resolved versions and inspect each downloaded package's license files, notices, source provenance, and enabled features. This document is not legal advice.

## Repository baseline

- The repository root `LICENSE` is MIT and gives copyright to Wayne Wang 韦恩卑鄙 (2026). Existing bilingual policy pages at `docs/en/governance/policies/license.md` and `docs/zh-cn/governance/policies/license.md` correctly identify the root file as canonical.
- The reviewed C# direct package references are `Microsoft.CodeAnalysis.CSharp` 4.12.0 in `src/dotnet/Techne.Loom.Common/Techne.Loom.Common.csproj` and `Microsoft.Extensions.Hosting` 10.0.8 in `src/dotnet/Techne.Loom.AgentOrchestrator/Techne.Loom.AgentOrchestrator.csproj`. Their transitive package graph is not inventoried here and must be captured from the actual restore graph before shipping notices/SBOM.
- No repository `THIRD-PARTY-NOTICES` or SBOM file currently exists. The R08 deliverable remains third-party notices/license text and machine-readable SBOM tied to every distributed runtime artifact. An empty or stale notice file is not evidence of closure.

## Rust and script-engine candidates

| Candidate | Screening evidence | Role considered | License / attribution | Decision |
|---|---|---|---|---|
| `mlua` 0.12.3 | crates.io lists MIT, MSRV 1.88 and Lua 5.1–5.5/Luau support | Rust binding to Lua; the plan's current prototype candidate | MIT metadata; inspect exact crate and enabled features at lock time | Candidate only; shared-Lua branch policy is authorized, while exact version/features and the implementation gate remain open |
| `serde` 1.0.230 | crates.io lists MIT OR Apache-2.0, MSRV 1.71 | Rust serialization | Preserve chosen license texts/notices for exact resolved graph | Candidate only |
| `serde_json` 1.0.157 | crates.io lists MIT OR Apache-2.0, MSRV 1.71 | JSON serialization | Preserve chosen license texts/notices for exact resolved graph | Candidate only |
| `clap` 4.6.10 | crates.io lists MIT OR Apache-2.0, MSRV 1.85 | CLI parsing | Preserve chosen license texts/notices for exact resolved graph | Candidate only |
| `cc` 1.15.0 | crates.io lists MIT OR Apache-2.0, MSRV 1.65 | Build-time C compiler integration if selected by dependency features | Build dependency still belongs in SBOM/provenance and license review | Candidate only |
| `tokio` 1.55.0 | crates.io lists MIT, MSRV 1.85 | Async runtime if required by the implementation | Include MIT notice if present in the resolved build graph | Candidate only; requirement not yet established |
| PUC-Rio Lua 5.4 | Lua upstream says Lua is distributed under its MIT license and requires copyright credit in product or documentation | Vendored/compiled Lua engine in the plan's current route | Ship the exact upstream copyright/license text and credit; record source archive/hash and local modifications | Candidate only; exact patch release/archive, vendor route and build flags are not frozen |

Sources: [mlua crate](https://crates.io/crates/mlua), [serde crate](https://crates.io/crates/serde), [serde_json crate](https://crates.io/crates/serde_json), [clap crate](https://crates.io/crates/clap), [cc crate](https://crates.io/crates/cc), [tokio crate](https://crates.io/crates/tokio), [Lua license](https://www.lua.org/license.html), [Lua 5.4 README](https://lua.org/manual/5.4/readme.html).

## Required checks before integration or distribution

1. Follow D04: the branch authoring target is shared Lua while C# remains the .NET default. The prior C#-only and Rust+CEL wording is being replaced. Adoption still requires exact lock-time license and provenance checks; policy authorization does not prove Lua can satisfy the R03 semantic, security, ABI, and performance gates.
2. Choose exact versions and source revisions; commit `Cargo.lock` for applications and record Rust toolchain, target triples, feature flags, vendored sources and hashes.
3. Generate a complete direct/transitive inventory for each actual runtime and build target. Separate runtime, build, test and tooling dependencies, and identify statically linked/vendored/system components.
4. Inspect each exact dependency's SPDX expression and bundled license/notice files. Record modifications/forks and satisfy all attribution and source obligations before artifacts are produced.
5. Emit an SBOM per published package/archive (or a signed release-set SBOM with unambiguous artifact digests) and include the corresponding `THIRD-PARTY-NOTICES` and upstream license texts in package/release documentation.
6. Run the repository's license-policy and vulnerability checks against the locked graph; record tool/version, database timestamp, exceptions, and results. No vulnerability conclusion is made in this screening document.
7. Keep package version identity governed by the shared release set. Dependency version updates must not create an independent Rust product version line.
