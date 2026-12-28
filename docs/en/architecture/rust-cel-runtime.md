# Rust and .NET Dual Runtime with Shared Lua

[中文](../../zh-cn/architecture/rust-cel-runtime.md) | [Architecture index](README.md) | [Execution plan](../../../plans/rust-runtime-conformance-plan.md)

## Status

The branch's approved migration target is a Rust runtime core plus the existing .NET compatibility runtime, using one shared Lua 5.4 script engine for workflow predicates and Build/Edit/Verify authoring. This is a target architecture, not a claim that Rust or Lua support is already implemented. Current released behavior remains the .NET runtime with C# 12 and Roslyn.

During migration, C# remains the default binding for existing .NET workflows. Lua is an explicit opt-in binding in .NET after the shared-engine gates pass, and the authoring language for the Rust runtime. A runtime must reject an unsupported binding; it must never relabel or silently translate a workflow.

## Contract Ownership

The migration reuses the current canonical contract:

- `runtimeBinding` identifies the runtime and CLI that own execution.
- `expressionBinding` identifies the language, language version, contract id/version, `requiredExpressionCapabilities`, and `compileFeedbackContract`.
- `ExpressionDefinition` carries `kind`, `source`, `entryPoint`, and `resultType`.
- `ExpressionCompileFeedback` follows `detailedCompileFeedbackV1` for successful and failed compilation.
- Context paths and types come only from the owning workflow's versioned context catalog.

A workflow has one root binding. Per-node and per-gate language overrides are not supported. The existing C# binding and Roslyn policy remain available to .NET workflows; Lua uses its own versioned binding and capability contract. The runtime fails closed on unknown languages, versions, capabilities, or contract revisions.

## Shared Lua Engine

The proposed engine embeds PUC-Rio Lua 5.4 through `mlua` with a pinned Lua source, toolchain, features, and build configuration. Rust calls the engine through its Rust API. .NET calls the same compiled engine through a versioned C ABI. Both hosts therefore share the same Lua implementation and script semantics rather than shipping separate interpreters.

Lua is limited to deterministic, synchronous operations over typed values and a read-only context API. A condition must return an actual boolean; Lua truthiness does not count. Build/Edit/Verify return typed tables which the host validates and serializes. Lua does not read or write workflow files, access the network or process, persist workflow state, or bypass built-in validation. The apphost owns file I/O, canonical JSON, model validation, state, persistence, and audit.

The engine must reject binary chunks and ambiguous tables, preserve exact numeric semantics or return a structured error, isolate state between calls, and enforce execution and memory budgets. These controls constrain reviewed workflow source; they are not a hostile-code sandbox. The .NET C ABI must define ownership, allocation, release, UTF-8, cancellation, concurrency, and error boundaries. No exception or panic crosses the ABI.

## Migration and Compatibility

1. Keep the current C# and Roslyn route working and tested.
2. Prove the Lua engine in a .NET host first, including Build/Edit/Verify, diagnostics, resource behavior, and C# regression tests.
3. Integrate that exact engine into Rust and compare both apphosts against pinned .NET conformance cases.
4. Keep AO and SO as separate runtime implementations over shared models and script facilities; neither orchestrator calls the other.
5. Preserve C# source when a skill migrates to Lua. Record translated source, translator identity, review, binding changes, compile feedback, and the chosen runtime. Runtime code never auto-translates.
6. Do not claim cross-runtime recovery of an in-flight instance until the persistence and lineage contract proves it. Existing C# instances continue to recover under the .NET runtime that owns them.

## Packages and Versioning

The Rust and .NET runtime packages join the same release set and consume the same development version job output. Every package in a published release set uses the exact same version and channel. The migration target is eight .NET RID packages, eight Rust RID packages, and one Abstractions package, validated as one 17-package closure before any release-set switch. Current nine-package locks remain authoritative until that closure is built and verified. Rust must not calculate or publish an independent version line.

NuGet remains the primary distribution route, with the existing exact-version GitHub fallback policy. Each RID artifact must include its runtime manifest, guide and contract documentation, required license notices, and an artifact-linked SBOM. A NuGet package with no package dependencies can still contain vendored or statically linked third-party code.

## Verification Gates

The migration plan in `plans/rust-runtime-conformance-plan.md` is the implementation authority. Its gates require:

- fixed, reviewed .NET expectations and a process adapter that invokes real apphosts;
- strict structural and behavioral comparison without sorting arrays or merging false with null;
- shared-engine and C ABI lifecycle tests, plus C# regression tests;
- AO/SO, persistence, wait/resume, Ask, MCP and CLI conformance;
- all eight RIDs built and smoke-tested on their target environments;
- a single exact-version release-set closure and package install/rollback rehearsal;
- dependency lock, third-party notices and SBOM evidence for actual artifacts.

The current work records one Linux x64 .NET CLI baseline. That is not Rust conformance and does not establish Windows, WSL, ARM, macOS, or release readiness.
