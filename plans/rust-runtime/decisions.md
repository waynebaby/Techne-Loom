# Rust runtime execution decisions

## D01 — Development package version and release-set parity

Status: required by the user; release-package integration remains gated on R06. The new Rust CI job tests the engine and .NET interop but does not publish or assign an independent package version.

Rust packages must use the exact version output from the existing shared version job and participate in the same release closure as the .NET packages. The current development workflow resolves one monotonic `-beta` version from `release-set.json`, packs the eight current RID runtime packages and the no-RID Abstractions SDK at that exact version, validates the release closure, and publishes the exact package set. The release-set authority explicitly requires all packages to share one exact version. The transition target in the migration plan is an explicitly validated 17-package closure (8 existing .NET runtime packages + 8 Rust runtime packages + Abstractions), with Rust package IDs and all indexes, locks, hashes, and consumers updated together. Do not independently calculate or publish Rust versions, and do not update checked-in package locks to a candidate version that is not published.

Evidence: `.github/workflows/publish-development.yml` (`version` job and package closure validation); `release-set.json` (`version_authority` and package declarations); `.github/instructions/loom-runtime.instructions.md`.

## D02 — Open-source notices and SBOM

Status: required by the user; exact R03.1/R03.2 locked graph and prototype notice are recorded; artifact-specific SBOM and package closure remain pending R08.

R08 must deliver a per-artifact dependency inventory, third-party notices/license text, and SBOM for the actual distributed artifacts, including vendored Lua or native code if selected. The root MIT license alone does not fulfill third-party attribution. Do not claim license compatibility or complete notices based only on crate registry metadata.

Evidence: `plans/rust-runtime/open-source-dependency-assessment.md`; plan §9 and §15.

## D03 — Shared expression and authoring engine

Status: resolved by D04; R03 remains gated on full implementation and conformance evidence.

The migration plan is the branch architecture baseline. Lua is approved as the shared-engine target, while C# remains the .NET compatibility default. A Linux x64 Rust prototype, versioned C ABI, and explicit .NET compiler route now exist; neither Lua nor Rust is a supported/released route until all R03 gates pass.

## D04 — Branch rule baseline follows the new dual-runtime plan

Status: normative rule/docs baseline completed and committed by the user's instruction; R03 implementation is in progress.

This branch's normative rules must follow `plans/rust-runtime-conformance-plan.md`: preserve C# and Roslyn as the .NET compatibility default, introduce Lua 5.4 through one shared Loom Script Engine, use that engine from Rust through the Rust API and from .NET through a versioned C ABI, and keep language/runtime selection explicit at the root binding. The former C#-only and Rust+CEL route statements are superseded for this branch. Lua must still be marked planned until the R03 prototype and contract gates pass. This rule decision does not approve a release, package publication, default-runtime switch, or removal of existing C# support.

Required scope: `.github/instructions/loom-workflow.instructions.md`, relevant AO/SO skill authoring references and agent prompts, bilingual runtime/roadmap/governance docs, and executable templates/fixtures as implementation proceeds. Retain C#-specific analyzer rules as C#-specific rules; do not apply them as a Lua API policy.
