---
name: Loom Workflow And Expression Rules
description: Workflow identity, execution state, dataflow, validation, and C#/shared-Lua binding rules for Loom workflow changes.
applyTo: ".agents/skills/**,src/rust/**,tests/rust/**,src/dotnet/**,tests/dotnet/**,docs/**,demos/**"
---

# Loom Workflow And Expression Rules

Use these rules when changing workflow templates, runtime state, workflow validation, external result projection, C# expressions, or workflow-facing tests and docs.

## Workflow Identity And Business Scope

- A workflow template's business steps must match its declared business intent. SO self-bootstrap and skill enhancement workflows may contain guide, asset review, aggregate, repair, and validation steps because those are their business purpose; business workflows for the skill being enhanced must not inherit those enhancement steps.
- Governed workflow instances must declare `taskType` and `workflowKind`. Use `skill_enhancement` with `so_self_bootstrap` for `/loom-skill-enhancement` self-bootstrap, `skill_enhancement` with `target_skill_enhancement` for an outer skill enhancement run, and a skill-specific task type with `target_skill_business` for the skill's domain workflow.
- Compile and load validation must reject incompatible `taskType`/`workflowKind` declarations before execution. A skill business task such as `requirement_generation` or `model_generation` must never execute an enhancement workflow merely because both use the SO runtime.
- `caseId` and `runId` identify one business execution and remain on the same external workflow copy through compile, run, resume, audit, and completion evidence. They are execution identity, not a replacement for business outputs.

## Current Implementation Contract

- Plan, replan, and execution are disk-backed and sessionless. MCP transport connections, host processes, and in-memory objects must not be required to recover business state.
- AO and SO are independent workflow executors with separate implementation identities, validators, and runtime behavior; they may share a framework-neutral execution core. Their public CLI, package, and release boundaries are unified through the `loom` apphost and `Techne.Loom.Runtime.<rid>` family.
- Each product owns one canonical `WorkflowInstance` as mutable business state. Events, audit records, logs, result envelopes, and large artifacts are companion records and must not become a second mutable execution truth.
- Planning Review is an implementation-planning edit loop. It may revise workflow drafts, templates, and default bundles before implementation, but it is not a runtime node, gate, MCP tool, or persisted execution state.
- Agent-facing workflow access is fragment-first: expose summaries, bounded JSON Pointer fragments, bounded events, and artifact manifests by default. Full workflow reads require an explicit purpose and configured size limits. CLI `compile` and `inspect-workflow` return a readable workflow JSON file path with concise size metadata, never the full document inline; bounded fragment commands remain the default read route.
- MCP is local stdio only for this scope. Existing local workflow command kinds, including explicitly authored Python and HTTP commands, are not MCP Web transport and must not be removed solely because MCP transport is stdio.
- For `/loom-skill-enhancement` self-bootstrap and every target-skill route under Loom Skill Orchestrator governance, bootstrap completes after exact RID package verification, direct apphost startup, and a fresh `--guide`; it does not require pre-guide fragment inspection or MCP registration. Bounded fragment access remains the default when a later workflow step needs workflow content.
- The published executable path comes from the extracted RID package entrypoint, not a launch descriptor. Validate package identity, exact version, RID, hash, manifest, and safe archive paths before extraction; when MCP is selected later, configure it with the direct apphost and record evidence only for that optional transport.
- An MCP application or command failure after dispatch remains a failure and must not be hidden by CLI retry. Every downstream external route must be dominated by the shared governance-entry check. AO and SO use the unified `loom agent` and `loom skill` CLI routes; their optional MCP entry points are `loom agent mcp stdio` and `loom skill mcp stdio`.

## Phase-Sliced Workflow Design

- Enable phase slicing at 40 or more authored state nodes; use 25 as a soft cap per phase. Exclude transition edges and synthetic harness nodes from the count. Existing oversized workflows receive warnings rather than automatic invalidation.
- Use a standalone versioned skeleton as a design view, not a runnable placeholder workflow. Freeze stable phase IDs/prefixes, entries/exits, typed imports/exports, dependencies, gate/terminal ownership, routes, and backedges before phase authoring. Display names may change without changing identity.
- The owning `context_fields` catalog is the sole authority for paths, JSON/container types, nullability, and caller/user/agent/runtime ownership. Skeleton interfaces derive their types from it. Shared business fields have one producing phase; producer phase is distinct from owner classification. Caller inputs use `p00_input.` and new/migrated IDs use stable phase prefixes.
- New workflows are fully strict. Mixed workflows explicitly mark each phase `phaseSliced` or `legacy`: migrated phases use strict prefixes and interface checks; legacy names receive warnings, but every cross-phase read/write remains declared and typed. Redo only the affected legacy phase and proven dependents; ambiguous dependencies widen the impact set.
- Cross-phase routes and backedges are declared exit-to-entry edges. Workers author only isolated phase fragments after interfaces freeze. They request interface changes instead of editing the frozen skeleton; the coordinator updates the skeleton and redoes only affected phases.
- Phase compilation uses an isolated typed harness for static graph, expression, projection, and interface checks only. It must not run business scripts, HTTP, AskUser, or subagents. Reports mark `staticOnly: true` and identify synthetic boundaries; synthetic evidence cannot satisfy business gates or final output checks.
- Merge requires exactly one result per expected phase, rejects missing/duplicate results and catalog/interface/route/ownership conflicts, writes a new candidate, and then invokes the complete owning `loom agent compile` or `loom skill compile` route. Merge success and local phase checks alone are not readiness.
- Impact compares structured definitions, catalog facts, dependencies, and interfaces, not hashes. Reuse only statically compatible unaffected phases; unknown dependency or ownership expands revalidation. Full compile is required after every merge.
- Phase slicing changes designs/templates and new workflow instances only. Do not migrate or overwrite active `WorkflowInstance` files, history, or pending results. Common owns shared contracts/checks; AO and SO remain independent modules with distinct validators, compilers, and runtime behavior under the unified `loom` CLI and release boundary.
- For an unstarted legacy Rust `rust-so` draft rejected by the target apphost before `Edit` executes, first probe a version-only Build through the target apphost: export the old draft to a temporary Lua starter, run its `Build` with the target runtime version and unchanged graph, then compile and verify semantics. If that probe cannot produce an acceptable candidate, rebuild with the current schema using the old flow only as a behavior reference. Keep the old file unchanged; never apply this path to a started instance or alter the existing .NET compatibility path. See [Legacy Rust SO Workflow Upgrade](../../.agents/skills/loom-skill-enhancement/reference/legacy-rust-workflow-upgrade.md).

## SO Workflow Validation Rules

- For target-skill templates under Loom Skill Orchestrator governance, the direct RID apphost route `loom skill compile` and workflow-load paths must reject missing business-output checks, ownership violations, and completion paths that can finish with governance-only evidence.
- `AskUser` workflow-node seams may request only user-owned inputs or decisions. Runtime-owned facts, provenance, and system-generated artifact paths belong to runtime-owned seams such as `WaitResume` or blocked-resume payloads. This ownership rule applies only to the workflow-node consumer; standalone XO Ask and `/loom-ask-user` do not require a workflow.
- Route-aware workflow templates must declare business-output checks and strongest-earned blocked outputs for each governed route so compile/load validation can prove meaningful business artifacts exist before completion or a runtime-owned wait boundary.

## External Result And Evidence Dataflow

- External transitions use one explicit projection contract: validate payload paths, extract `resumeOutputKey` relative to the payload, write the extracted value to `outputPath`, and apply explicit `outputBindings`. Governed templates must not rely on implicit wrapper nesting.
- `satisfiesGateIds` and `publishesOutputFamilies` are declarations, not evidence. Every required output family needs a reachable producer and a concrete `outputPath` or `outputBindings` projection into the current workflow instance context before a check can pass.
- Governed checks must declare value semantics when empty strings, arrays, objects, or booleans have business meaning. Missing and empty evidence must remain distinguishable in validation and diagnostics.
- A persisted `Failed` instance can recover to the previous state and resume only when the request identifies the most recent failed transition belonging to that state. Missing failure history, previous state, or ownership evidence fails closed. Recovery preserves failed history and evidence, restores `Running`, and retries from that state. A `Succeeded` instance remains terminal and requires a fresh external workflow copy.
- `loom skill` commands that read or mutate one persisted workflow file must hold its adjacent cross-process file lock for the complete load, execution, and persistence operation. A contending process must re-read the workflow file after acquiring the lock.
- Verified audit-step copies must carry `audit-reuse.json` provenance and `artifact_origin: verified-copy`; they are presentation continuity only and cannot replace workflow execution, event logs, checks, guide evidence, or completion evidence.

## Expression Contract Rules

- New AO and SO sessions on development and main use only the Rust apphost and Lua 5.4, including schema generation, design, compile, execution and MCP. Keep C# and the .NET apphost solely for existing sessions with the original version and binding. Do not auto-downgrade.
- Each workflow declares exactly one root `runtimeBinding` and `expressionBinding` with language, language version, contract id/version, `requiredExpressionCapabilities`, and `compileFeedbackContract`. The runtime must reject a language it does not implement. Do not introduce parallel capability field names or per-node/per-gate language overrides.
- Keep the current C# route intact while adding Lua. Roslyn API exposure remains owned by one typed `RoslynCapabilityCatalog` in `Techne.Loom.Common`; each entry identifies a stable capability id, execution surface, exact semantic symbol/signature, required assembly, constraint policy, diagnostic guidance, and documentation id. Do not approve a platform namespace or type with a wildcard.
- The C# catalog remains the policy authority for both C# semantic analyzers. Method-name or syntax-only allowlists are insufficient; aliases, fully qualified names, extension methods, overloads, static members, conversions, lambdas, and referenced symbols must resolve to an approved catalog entry.
- C# expressions use native C# syntax. PowerShell forms such as `[regex]::Match(...)` must fail with a correction to `Regex.Match(...)`; C# Regex use must select an approved overload with explicit finite constraints.
- Lua expressions use the versioned shared engine and the documented read-only typed host API. Conditions return strict booleans; Lua truthiness is not a predicate result. The host owns files, canonical JSON, workflow validation, state, and persistence. Lua receives no direct file, network, process, or persistence capability.
- Build/Edit/Verify scripts use the shared engine's versioned signatures and preserve the existing typed workflow ownership checks. Scripts cannot read or write workflow files directly, return canonical JSON text as a bypass, or replace built-in validation.
- C# and Lua execution is synchronous and deterministic under explicit resource budgets. Reject async constructs and unbounded resource use. The timeout and capability checks are not a hostile-code sandbox; docs must state the trusted-template boundary.
- The C# Regex rules remain specific to C#: positive finite explicit `TimeSpan` timeout no greater than 5 seconds and an allowlisted `RegexOptions` combination. Lua pattern operations must use the separately documented bounded host helper; do not imply the C# Regex API is available in Lua.
- Guard, succeed, and gate pass expressions use structured `ExpressionDefinition` with `kind`, `source`, `entryPoint`, and `resultType`. String shorthand is accepted only with an explicit supported binding and version; serializers always write the structured form. Legacy or unsupported-language source fails closed.
- The runtime executes immutable compiled boolean predicates; compile and execute lifecycles are separate, and validate, compile, run, and resume use the selected binding's compiler/router.
- Expression and builder input is trusted, reviewed workflow source. An analyzer, reference allowlist, read-only contract API, or resource budget is a constraint boundary, not a malicious-code sandbox.
- `compile` must emit structured `ExpressionCompileFeedback` for every expression: status, language/version, contract identity, location, source span, stable diagnostic code/category, severity, actionable message, suggested fix, referenced symbols, and compiler identity. Success also records resolved kind, entry point, result type, capabilities, and warnings.
- Both C# and Lua routes must implement `detailedCompileFeedbackV1` before the route is marked supported. Host exceptions alone do not satisfy the contract.
- Rust uses the shared Lua engine through its native Rust API; .NET uses the same engine through a versioned C ABI. Do not add a second Lua implementation, CEL evaluator, or Rust source execution route under this plan.
- Node.js and Python remain adapter/ecosystem routes. They do not automatically become workflow expression languages or independent evaluators.
- Cross-language or cross-runtime migration belongs to the skill. Translate C# to Lua only through an explicit reviewed migration, update binding/version/capabilities, and preserve original source, translated source, translator identity, review, and compile evidence. Runtimes never auto-translate workflow expressions.
