# Rust runtime execution decisions

## D01 — Development package version and release-set parity

Status: required by the user; implementation not yet applied.

Rust packages must use the exact version output from the existing shared version job and participate in the same release closure as the .NET packages. The current development workflow resolves one monotonic `-beta` version from `release-set.json`, packs the eight current RID runtime packages and the no-RID Abstractions SDK at that exact version, validates the release closure, and publishes the exact package set. The release-set authority explicitly requires all packages to share one exact version. The transition target in the migration plan is an explicitly validated 17-package closure (8 existing .NET runtime packages + 8 Rust runtime packages + Abstractions), with Rust package IDs and all indexes, locks, hashes, and consumers updated together. Do not independently calculate or publish Rust versions, and do not update checked-in package locks to a candidate version that is not published.

Evidence: `.github/workflows/publish-development.yml` (`version` job and package closure validation); `release-set.json` (`version_authority` and package declarations); `.github/instructions/loom-runtime.instructions.md`.

## D02 — Open-source notices and SBOM

Status: required by the user; exact Rust graph pending.

R08 must deliver a per-artifact dependency inventory, third-party notices/license text, and SBOM for the actual distributed artifacts, including vendored Lua or native code if selected. The root MIT license alone does not fulfill third-party attribution. Do not claim license compatibility or complete notices based only on crate registry metadata.

Evidence: `plans/rust-runtime/open-source-dependency-assessment.md`; plan §9 and §15.

## D03 — Shared expression and authoring engine

Status: unresolved; blocks R03 implementation.

The migration plan's Lua candidate conflicts with the current workflow instruction that supports C# authoring only and states the Rust route as CEL. R01 may continue collecting independent evidence, but implementation of the shared script engine must wait until the policy is reconciled and the appropriate repository instructions and bilingual docs are updated.
