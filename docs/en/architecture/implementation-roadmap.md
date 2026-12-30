# Implementation Roadmap

[中文](../../zh-cn/architecture/implementation-roadmap.md) | [Root](../README.md)

This page is the approved repository handoff roadmap for Techne Loom.

It exists so another agent can continue work from the public docs alone, without needing hidden planning context.

## Status Snapshot

- The public framing now positions Techne Loom as a verifiable semantic and execution interoperability layer above Agent Skills.
- The active .NET release publishes eight self-contained `Techne.Loom.Runtime.<rid>` packages and the no-RID `Techne.Loom.Abstractions` SDK at one exact version and channel.
- Loom Skill Orchestrator remains an independent implementation module exposed through the unified `loom skill` route and shared runtime package family.
- Loom Agent Plan-Execution Orchestrator remains an independent implementation module exposed through `loom agent`; the same `loom` apphost also provides `loom skill` and the single top-level `loom ask` route.
- Workflow IR, compile/validation feedback, runtime binding, wait/resume, local MCP governance, provenance, and audit evidence are current public foundations.
- [Skill Interoperability](skill-interoperability.md) records the evidence, current product surface, and limits of the interoperability claim.
- Cross-host target profiles, adapters, loss accounting, dependency/environment portability, and host-matrix conformance remain staged follow-up work.

## Source And Scope Rules

- Historical workflow-tracking material may inform comparisons, but it is not part of the public product contract.
- Define public behavior only from repository code, tests, package contracts, and authored docs.
- Do not copy implementation or documentation from any non-public source into this repository.
- Keep the public core protocol-neutral and product-neutral at the `Abstractions` and `Common` layers.

## Modules And Runtime Release Boundary

| Product | Role | Current repository state |
| --- | --- | --- |
| `Techne.Loom.Abstractions` | Public workflow/task-tracking contracts | Implemented in `.NET` |
| `Techne.Loom.Common` | Host-agnostic runtime helpers | Implemented in `.NET` |
| `Techne.Loom.SkillOrchestrator` | Deterministic skill workflow execution | Independent module in the unified `Techne.Loom.Runtime.<rid>` release family |
| `Techne.Loom.AgentOrchestrator` | Agent planning, re-planning, workflow execution, and continuation | Independent module in the unified `Techne.Loom.Runtime.<rid>` release family |

Agent and Skill remain independent implementation modules with distinct workflow semantics. They share one public `loom` apphost and package release boundary; neither is the host or child runtime of the other.

## Approved Phase Map

1. Repo framing
   Public mono-repo skeleton, bilingual docs layout, source-provenance clarity, root execution rules.
2. Core contract extraction
   Public workflow model, engine/store/dispatcher contracts, namespace cleanup, dependency slimming.
3. Common runtime split
   Serialization, clocks, IDs, in-memory/file-backed stores, expression evaluation, visualization plumbing.
4. Skill module route (`loom skill`)
   Deterministic workflow execution, local tool execution, wait/resume handling, stable CLI contract.
5. Agent module route (`loom agent`)
   Exploratory orchestration over a CLI/package contract, mutable workflow + append-only event/snapshot log, control seams that weave out and are surfaced through blocked protocol payloads.
6. Protocol and cross-language preparation
   Canonical workflow/control contracts, transport-neutral boundaries, Node.js/Python alignment surfaces.
7. OSS hardening
   CI, packaging metadata, tests, examples, docs completion, release hygiene.

## Expression Runtime Roadmap

- Current .NET route: C# expressions compiled by Roslyn through the canonical root `runtimeBinding` and `expressionBinding` contract. All predicate compilation emits `detailedCompileFeedbackV1`.
- Adapter route: Node.js and Python may provide ecosystem adapters, but neither host language becomes an expression language automatically. Each future adapter must implement the same structured compile-feedback contract first.
- Approved migration target: a Rust runtime core and the existing .NET compatibility runtime share one Lua 5.4 script engine. Rust calls it through the Rust API; .NET calls the same engine through a versioned C ABI. This is not Rust source execution. Both routes reuse `ExpressionDefinition`, `requiredExpressionCapabilities`, `compileFeedbackContract`, and `ExpressionCompileFeedback`.
- C# and Roslyn remain the default .NET compatibility route. Lua is explicit opt-in during migration and must not be described as available before its shared-engine gate passes. Cross-language translation remains skill-owned and preserves original source, translated source, tool, review, binding, and compile evidence.

## Current And Next Slices

### Completed or substantially complete

- Root governance rules and bilingual README landing pages.
- Public `.NET` contract and common runtime layers.
- Loom Skill Orchestrator module, unified CLI output contract, sidecar JSON contract, and focused tests.
- Loom Agent Plan-Execution Orchestrator module and the `loom agent` route for compile, run, and resume, alongside the shared `loom --guide` surface and control payload contract.
- Workflow IR with explicit states, transitions, routes, seams, gates, ownership, and output evidence.
- Disk-backed run/resume, local MCP descriptor binding, provenance, and audit artifact continuity.
- Bilingual interoperability architecture and community evidence pages.

### Next recommended slice

- Define `loom-target-profile` and host capability fields for paths, frontmatter, tools, hooks, permissions, and context mode.
- Build read-only host adapters and machine-readable semantic loss reports before attempting write-back conversion.
- Expand activation, script, MCP, permission, runtime, and resume probes into a fixed cross-host conformance corpus.
- Add dependency/environment contracts and a policy IR that can fail closed when a host cannot express a requirement.
- Prepare signed package, SBOM, publisher trust, and revocation evidence rather than relying on prose provenance alone.
- Continue solution-wide CI/build/test/pack hardening and Node.js/Python schema-facing preparation.

## Review And Commit Cadence

- Treat each major slice as a review gate.
- Run a review, validation, and commit loop supported by the execution environment or active agent after every major slice before starting the next.
- As a default planning rule, keep each slice at or below 50 changed files when practical.
- Even below 50 files, still review immediately when the slice changes protocols, schemas, package seams, or runtime control behavior.

## Handoff Checklist For Another Agent

1. Read `AGENTS.md`.
2. Read this roadmap page.
3. Read `guides/ao-guide.md` and `guides/so-guide.md`.
4. Check `git status` and scope the next slice explicitly.
5. Keep the next slice small enough for evidence-based review.
6. Before moving beyond that slice, complete a review, validation, and commit loop supported by the execution environment or active agent.

## Important Do-Not-Regress Rules

- Keep Agent and Skill independent as implementation modules while using one `loom` apphost, unified runtime package family, and module-scoped command routes.
- Keep `Abstractions` and `Common` free of private cloud/AI product assumptions.
- Keep workflow file and CLI sidecar contracts explicit and machine-first.
- Keep public docs bilingual and mirrored by path.
