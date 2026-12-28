# Open-source dependency and license assessment

Status: updated with the exact Rust lock inventory and current candidate packaging paths. This is an implementation inventory, not release approval or a completed legal review.

Reviewed: 2026-12-28. The Rust lock is `src/rust/Cargo.lock`; the workspace pins Rust/Cargo 1.90.0, and `mlua = 0.12.3` enables only `lua54` and `vendored`. The lock contains 36 registry crates, including build-only and target-conditional crates. Candidate packages now carry per-RID SPDX data and collected license text, but release packaging still requires final target-specific reconciliation, vulnerability/license checks and artifact provenance. This document is not legal advice.

## Repository baseline

- The repository root `LICENSE` is MIT and gives copyright to Wayne Wang 韦恩卑鄙 (2026). Existing bilingual policy pages at `docs/en/governance/policies/license.md` and `docs/zh-cn/governance/policies/license.md` correctly identify the root file as canonical.
- The reviewed C# direct package references are `Microsoft.CodeAnalysis.CSharp` 4.12.0 in `src/dotnet/Techne.Loom.Common/Techne.Loom.Common.csproj` and `Microsoft.Extensions.Hosting` 10.0.8 in `src/dotnet/Techne.Loom.AgentOrchestrator/Techne.Loom.AgentOrchestrator.csproj`. Their transitive package graph is not inventoried here and must be captured from the actual restore graph before shipping notices/SBOM.
- `src/rust/THIRD-PARTY-NOTICES.md` records the exact Cargo lock inventory and declared license expressions; `src/rust/THIRD-PARTY-LICENSES.txt` contains the license texts found in the cached crate sources, including target-conditional entries and the required Unicode notice. It explicitly records that `mlua-sys` 0.14.0 declares MIT but has no license text file in the cached source. Rust candidate packages generate a RID-specific SPDX 2.3 document; the .NET runtime packaging target generates a managed SBOM from each self-contained bundle and its dependency graph. These candidate records are not completed license closure or release approval. The Abstractions SDK has no `PackageReference`; packaging evidence fails closed if its nuspec adds a dependency, while its current evidence SBOM covers its package/assembly rather than a .NET runtime graph.

## Rust and script-engine candidates

| Candidate | Screening evidence | Role considered | License / attribution | Decision |
|---|---|---|---|---|
| `mlua` 0.12.3 / `mlua-sys` 0.14.0 | Exact versions and checksums are in `src/rust/Cargo.lock`; `mlua` has only `lua54` and `vendored` enabled | Rust binding to Lua 5.4 | `mlua` declares MIT and has a packaged license file. `mlua-sys` declares MIT, but no license text file was present in its cached source; the collected text file marks this gap | Used by the Rust candidate; missing `mlua-sys` text remains a notice reconciliation item |
| `lua-src` 551.1.1 | Exact lock checksum `fc850974ab58b3b4bb65ac2415a077861a1c16b087629ee01cd04ccb9c82be61`; package embeds Lua 5.4.9; runtime `_VERSION` test passes | Vendored PUC-Rio Lua 5.4 source | MIT; package contains the Lua copyright and license text | Used in R03.1 prototype; LuaJIT is not the linked engine |
| `luajit-src` 210.7.5+63c8f1a | Pulled into the build graph by `mlua-sys`'s `vendored` feature; its vendored build code selects it only under the separate `luajit` feature | Unused build dependency in the current Lua 5.4 configuration | MIT; package license inspected and retained in the lock review | Not compiled as the interpreter. Keep it in build SBOM/license inventory unless the dependency route is replaced |
| `serde` 1.0.230 / `serde_json` 1.0.157 | Exact versions and checksums are in `src/rust/Cargo.lock` | Serialization and JSON host context | Both declare MIT OR Apache-2.0; the collected text includes MIT for this SPDX alternative | Used by the candidate; values outside the supported Lua representation are rejected before conversion |
| `cc` 1.16.0 | Exact version and checksum are in `src/rust/Cargo.lock` | Build-time C compiler integration in the vendored Lua build graph | MIT OR Apache-2.0; MIT text is collected | Build dependency retained in the lock and package inventory |
| PUC-Rio Lua 5.4.9 | Locked through `lua-src` 551.1.1; runtime version test reports Lua 5.4 | Vendored/compiled engine | Required Lua copyright credit and license text are in `THIRD-PARTY-NOTICES.md`; the wrapper and Lua license text are in `THIRD-PARTY-LICENSES.txt` | Used by the candidate engine; target-package and release gates remain separate |

The complete exact-version registry inventory is in `src/rust/THIRD-PARTY-NOTICES.md`; its collected source texts and known missing file are documented in `src/rust/THIRD-PARTY-LICENSES.txt`. Lua attribution is also documented in the notice. The package SBOM records declared SPDX expressions and checksums; it leaves third-party license conclusions as `NOASSERTION`.

## Required checks before integration or distribution

1. Follow D04: the branch authoring target is shared Lua while C# remains the .NET default. R03 implementation remains gated on semantic, security, ABI and performance evidence.
2. The candidate build pins `Cargo.lock`, Rust 1.90.0, target triple, exact mlua feature flags, Lua 5.4.9 runtime version and the `lua-src` package checksum. Repeat the inventory for each platform build and dependency change.
3. Generate a complete direct/transitive inventory for each actual runtime and build target. Separate runtime, build, test and tooling dependencies, and identify statically linked/vendored/system components.
4. Inspect each exact dependency's SPDX expression and bundled license/notice files. Record modifications/forks and satisfy all attribution and source obligations before artifacts are produced.
5. Candidate output contains per-RID runtime SPDX documents and the .NET runtime pack target emits a managed SBOM for its bundled apphost and resolved dependencies. Before release, verify these inventories against every distributed package/archive (or create a signed release-set SBOM with unambiguous artifact digests), reconcile missing upstream text such as `mlua-sys`, and retain the corresponding notices and license texts.
6. Run the repository's license-policy and vulnerability checks against the locked graph; record tool/version, database timestamp, exceptions, and results. No vulnerability conclusion is made in this screening document.
7. Keep package version identity governed by the shared release set. Dependency version updates must not create an independent Rust product version line.
