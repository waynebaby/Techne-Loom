# Open-source dependency and license assessment

Status: updated with the exact R03.1 Rust prototype lock and build evidence. This is an implementation inventory, not release approval or a completed package SBOM.

Reviewed: 2026-12-28. The Rust prototype lock is `src/rust/Cargo.lock`; the captured build used Rust/Cargo 1.90.0, Linux x64, Debian GCC 12.2.0, `mlua = 0.12.3` with only the `lua54` and `vendored` mlua features. Release packaging still requires a complete target-specific inventory, notices, SBOM, vulnerability/license checks and artifact provenance. This document is not legal advice.

## Repository baseline

- The repository root `LICENSE` is MIT and gives copyright to Wayne Wang 韦恩卑鄙 (2026). Existing bilingual policy pages at `docs/en/governance/policies/license.md` and `docs/zh-cn/governance/policies/license.md` correctly identify the root file as canonical.
- The reviewed C# direct package references are `Microsoft.CodeAnalysis.CSharp` 4.12.0 in `src/dotnet/Techne.Loom.Common/Techne.Loom.Common.csproj` and `Microsoft.Extensions.Hosting` 10.0.8 in `src/dotnet/Techne.Loom.AgentOrchestrator/Techne.Loom.AgentOrchestrator.csproj`. Their transitive package graph is not inventoried here and must be captured from the actual restore graph before shipping notices/SBOM.
- `src/rust/THIRD-PARTY-NOTICES.md` now records the exact Rust prototype lock inventory and Lua attribution. No artifact-specific SBOM exists yet, and the notice is not a completed NuGet/release package license closure. R08 still requires verified notices and machine-readable SBOM tied to every distributed artifact.

## Rust and script-engine candidates

| Candidate | Screening evidence | Role considered | License / attribution | Decision |
|---|---|---|---|---|
| `mlua` 0.12.3 / `mlua-sys` 0.14.0 | Exact versions and checksums are in `src/rust/Cargo.lock`; `mlua` has only `lua54` and `vendored` enabled | Rust binding to Lua 5.4 | MIT; exact crate `LICENSE` files inspected | Used in R03.1 prototype; not yet approved for a distributed package |
| `lua-src` 551.1.1 | Exact lock checksum `fc850974ab58b3b4bb65ac2415a077861a1c16b087629ee01cd04ccb9c82be61`; package embeds Lua 5.4.9; runtime `_VERSION` test passes | Vendored PUC-Rio Lua 5.4 source | MIT; package contains the Lua copyright and license text | Used in R03.1 prototype; LuaJIT is not the linked engine |
| `luajit-src` 210.7.5+63c8f1a | Pulled into the build graph by `mlua-sys`'s `vendored` feature; its vendored build code selects it only under the separate `luajit` feature | Unused build dependency in the current Lua 5.4 configuration | MIT; package license inspected and retained in the lock review | Not compiled as the interpreter. Keep it in build SBOM/license inventory unless the dependency route is replaced |
| `serde` 1.0.230 | crates.io lists MIT OR Apache-2.0, MSRV 1.71 | Rust serialization | Preserve chosen license texts/notices for exact resolved graph | Candidate only |
| `serde_json` 1.0.157 | Exact version and checksum in `src/rust/Cargo.lock` | Parse JSON host context and map exact supported values into isolated Lua values | MIT OR Apache-2.0 | Used by the R03.2 prototype; decimal and unsigned values outside `i64` are rejected before Lua conversion |
| `clap` 4.6.10 | crates.io lists MIT OR Apache-2.0, MSRV 1.85 | CLI parsing | Preserve chosen license texts/notices for exact resolved graph | Candidate only |
| `cc` 1.15.0 | crates.io lists MIT OR Apache-2.0, MSRV 1.65 | Build-time C compiler integration if selected by dependency features | Build dependency still belongs in SBOM/provenance and license review | Candidate only |
| `tokio` 1.55.0 | crates.io lists MIT, MSRV 1.85 | Async runtime if required by the implementation | Include MIT notice if present in the resolved build graph | Candidate only; requirement not yet established |
| PUC-Rio Lua 5.4.9 | Locked through `lua-src 551.1.1`, checksum in `Cargo.lock`; runtime version test reports Lua 5.4 | Vendored/compiled engine | `src/rust/THIRD-PARTY-NOTICES.md` includes the required Lua copyright credit and license text | Used in Linux x64 prototype; distribution still requires per-artifact notice/SBOM and target verification |

Sources: [mlua crate](https://crates.io/crates/mlua), [serde crate](https://crates.io/crates/serde), [serde_json crate](https://crates.io/crates/serde_json), [clap crate](https://crates.io/crates/clap), [cc crate](https://crates.io/crates/cc), [tokio crate](https://crates.io/crates/tokio), [Lua license](https://www.lua.org/license.html), [Lua 5.4 README](https://lua.org/manual/5.4/readme.html).

## Required checks before integration or distribution

1. Follow D04: the branch authoring target is shared Lua while C# remains the .NET default. R03 implementation remains gated on semantic, security, ABI and performance evidence.
2. R03.1 now pins and records `Cargo.lock`, Rust 1.90.0, target triple, exact mlua feature flags, Lua 5.4.9 runtime version and the `lua-src` package checksum. Repeat the same inventory for every platform build and any dependency change.
3. Generate a complete direct/transitive inventory for each actual runtime and build target. Separate runtime, build, test and tooling dependencies, and identify statically linked/vendored/system components.
4. Inspect each exact dependency's SPDX expression and bundled license/notice files. Record modifications/forks and satisfy all attribution and source obligations before artifacts are produced.
5. Emit an SBOM per published package/archive (or a signed release-set SBOM with unambiguous artifact digests) and include the corresponding `THIRD-PARTY-NOTICES` and upstream license texts in package/release documentation.
6. Run the repository's license-policy and vulnerability checks against the locked graph; record tool/version, database timestamp, exceptions, and results. No vulnerability conclusion is made in this screening document.
7. Keep package version identity governed by the shared release set. Dependency version updates must not create an independent Rust product version line.
