---
name: loom-plan-execution
description: Guide-first plan execution skill that routes through Techne Loom package docs and Loom Agent Plan-Execution Orchestrator runtime surfaces.
---

# /loom-plan-execution

## Stage-Specific Required References

Keep this entrypoint at or below 200 lines. Detailed contracts live in this skill's own reference directory; read the applicable contract before the named stage, not just its summary.

- Before acquiring dependencies or dispatching any named agent: [Runtime Acquisition And Agent Dispatch](./reference/runtime-and-dispatch.md).
- Before planning, replanning, workflow design, or validation: [Planning And Validation Contract](./reference/planning-and-validation.md).
- Before execution, progress reporting, recovery, or completion: [Execution And Reporting Contract](./reference/execution-and-reporting.md).

## Runtime Version

<!-- skill-package-version-block:start -->
- Current published Loom runtime version for the Agent module: `0.5.24-beta`.
- This block is refreshed whenever the published Loom runtime changes, so this skill remains aligned with the latest package set.
<!-- skill-package-version-block:end -->

## Beta Runtime Selection

For an officially supported beta release, bind the exact version and host RID before choosing an implementation. For new CLI and local MCP operations, prefer the matching exact-version Rust package `Techne.Loom.Runtime.Rust.<rid>` when its publication is confirmed. If that exact Rust package is confirmed absent from the selected authoritative feed, use only the .NET package `Techne.Loom.Runtime.<rid>` at the same exact version. A timeout, blocked source, hash failure, invalid package, or ambiguous lookup is not proof of absence and must not trigger fallback. Use the installed matching Loom apphost directly. Check `loom --version`, `loom --capabilities`, and `loom --guide`, then use `loom agent` or `loom skill` for workflow operations. Keep recorded workflows on their stored implementation and version. Never mix versions, float to `latest`, or replace a corrupt candidate with .NET.

Preserve implementation identity for workflow sessions. C# workflow scripts, legacy .NET workflows, and any recorded session remain bound to the .NET apphost and exact version that created them; resume with that same validated implementation and version. New Rust-backed workflows use their Rust binding and likewise stay on that apphost/version. Keep CLI/MCP implementation selection separate from workflow session migration. MCP configuration must launch the exact selected apphost with the owning route (`agent mcp stdio` or `skill mcp stdio`), and MCP remains optional.

## Mission

This skill does not hide package setup behind its own template. It first points the user to the package and guide surface that matches the current CI/CD-managed skill package version block, then routes execution through the applicable Loom Agent Plan-Execution Orchestrator runtime surface.

Once the skill-bound version is chosen, detect one supported host RID, acquire and verify the exact implementation package selected by Beta Runtime Selection (Rust first for a supported beta; .NET only after confirmed Rust-package absence), extract it safely, then directly run `loom.exe --guide` on Windows or `loom --guide` on Unix. Verify the JSON version and readable contained `guide_path`; for workflow design, also require absolute readable `contract_docs_root`, `contract_index_path`, and `builder_template_path` from the same package version before planning or downstream work. The package carries the English docs; no guide page is embedded in the apphost.

When the caller is explicitly debugging this skill inside the current repository and asks to use the current source tree, this skill may build and use the local Loom Agent Plan-Execution Orchestrator repo output instead of downloading package assets. That local-source override is for repository debugging only and does not create a second official execution authority.

This skill uses Loom Agent Plan-Execution Orchestrator as the official execution authority. Only direct `loom.exe agent run`/`loom.exe agent resume` on Windows or `loom agent run`/`loom agent resume` on Unix count as official skill runs. Other paths remain outside official execution.

Business-outcome-first rule: when the caller request or plan content (for example `testplan.md`) clearly targets business execution outputs, this skill must treat that business outcome as the primary completion target and must not drift into AO meta-execution-only activity.

## Read This First

- Shared terminology authority: use the English workflow-terminology page supplied through the validated runtime `referencePackManifest` when available; Chinese mirrors are localization aids only. Do not locate documentation by traversing from an installed skill directory.

- Runtime binding authority: this skill records only the exact bound unified Loom runtime package version. The host derives OS, architecture, Linux libc, RID, and apphost from the current machine; do not persist those transient details in checked-in skill state.

## Published Runtime Transport Rule

Published Agent execution uses the unified self-contained `loom` apphost through `loom agent` and never requires MCP. Optional Skill/MCP support is a separate module route; it cannot gate runtime package acquisition or guide capture. A dispatched MCP application failure remains a failure.

## Agent-Facing User Questions

Use `/loom-ask-user` by default for structured clarification or choices that an agent needs outside an authored workflow, and batch known independent questions. Submitted sessions return validated typed answers and a receipt; unattended direct answers have no receipt and must carry a clear agent-generated, user-unconfirmed warning. When the host explicitly identifies autopilot or unattended mode, apply the [unattended AskUser policy](../loom-ask-user/SKILL.md) before acquiring a runtime for the ask or invoking a blocking question tool, browser, or wait. For this skill's own questions and workflow `AskUser` boundaries, use the same active runtime-returned endpoint's supported HTTP session/submission flow for context-supported, type-valid answers only when genuine human approval is not required; never start another worker, guess routes, or expose credentials. Otherwise provide best-supported warned suggestions without fabricating a receipt or approval, and leave the workflow or human approval waiting when required. Preserve the absence explanation in writable additional-context or existing question `context` before a session starts; never mutate an active contract or invent wire fields. Do not make a workflow prerequisite. Use an optional AO `AskUser` node only when an authored workflow owns a user-owned value and must project the answer back into that same `WorkflowInstance`; runtime-owned facts, provenance, and artifact paths stay on runtime-owned boundaries. Outside autopilot, use the normal approved interactive route; if the selected published apphost lacks standalone `ask`, report the exact capability gap instead of silently substituting an agent-native form or workflow node.

## Workflow File Language

For user-facing replies, use the language the user explicitly requested; when they did not specify one, use the language they are using in the current conversation. Keep workflow definition files in English as required below.

Workflow definition files are the canonical English information carrier across AO, SO, and skills being enhanced under Loom Skill Orchestrator governance. Keep workflow-owned schema keys, node and transition names/descriptions, workflow phases, expressions, hints, failure guidance, evidence references, and control metadata in English. Keep user/business payload values and localized user-facing output in their source or requested language; localization belongs in the presentation layer and must not change workflow keys or control semantics.

## Caller File Preparation Contract

Before one CLI call, the caller must prepare the complete input set on disk and close every input file. Pass paths only for `--script-file`, `--input-file`, `--base-workflow-file`, `--verify-script`, `--reference-workflow-file`, `--patch-content-file`, `--patch-target`, `--workflow-file`, `--objective-file`, `--context-file`, `--instance-file`, and `--result-file`.

Do not pass script source, JSON, patch replacement text, or reference content inline. Do not ask the CLI or a later step to create a missing input or repair an earlier partial file. The CLI preflights all required input files before reading or writing. Destination files such as candidate, verification, and audit outputs may be created by the CLI.

## Workflow Template And Execution-Copy Identity

All skill-owned workflow templates and new execution copies use `<ownerSkillSlug>--<purpose>.json`. This skill uses `loom-plan-execution` as its `ownerSkillSlug`; migrate legacy unprefixed templates when updating them. The first run creates one prefixed external copy, and every `resume` reuses that exact file and preserves its `caseId`/`runId` without recopying, renaming, or creating a new instance.

## Selective JSON Reading

For JSON larger than 16 KiB (16,384 UTF-8 bytes), default to selective inspection: use search or regex only to locate the target key or path, then read a bounded line window and expand as needed. For minified JSON or unsafe line slices, use JSON Pointer or a structured parser to extract the needed subtree. Read the full JSON only when the user explicitly requests it or whole-document validation requires it. This rule applies to JSON data; `.agent.md` role contracts remain a separate full-read requirement. For large workflows and review results, return an existing readable file path plus a bounded status/summary, needed JSON Pointer fragments, and evidence locations. Do not dump the complete workflow JSON into the conversation. Whole-document parsing or validation stays file-backed; full conversational output requires an explicit request and applicable size limits.

## Guide Hub Structure

The repository source guide pages live under `docs/en/guides/` and are packaged recursively into the exact runtime documentation bundle. This source-tree location is not relative to the installed skill; at runtime use the absolute `docs_root` and `guide_path` returned by a successful exact-apphost `--guide` result. This skill publishes no AO guide files; use `reference/ao-skill-reference.md` for runtime acquisition and the fresh extracted guide for version-specific authority.

Follow the current skill package version block first, then derive the matching package surface:

- Package indexes remain skill-local references; runtime AO guide paths are the absolute `docs_root` and `guide_path` returned by the selected apphost's successful `--guide`, not paths relative to this skill.
- Do not add or publish any AO guide file under this skill; use the fresh guide returned by direct `loom.exe --guide` or `loom --guide` from the exact locked package.

- Workflow designer subagent: `assets/agents/loom-plan-execution-workflow-designer.agent.md`
- SO governance designer-contract review: [Workflow Designer Contract Reviewer](assets/agents/loom-plan-execution-workflow-designer-contract-reviewer.agent.md). Its versioned summary and report are unconfirmed agent analysis, not human approval; independently validate the same instance, current wait, report, and exact citations before continuing. Until a deployable verifier exists, leave this review waiting.
- Loom Skill Orchestrator governance baseline assets for AO enhancement:
	- Per-run plan output: `<execution-output-root>/plan/skill-plan.md` (runtime-owned; not a stable skill asset)
	- `assets/so-workflow/loom-plan-execution--so-template.json` (pinned .NET C# template)
	- `assets/so-workflow/loom-plan-execution--so-template.lua.json` (new beta Rust Lua template; copy externally and bind `rust-so` plus the exact locked version before use)
	- `assets/so-workflow/so-package-lock.json`
	- `assets/so-workflow/node-to-file-map.md`
- `assets/so-workflow/reference/ao/runtime-contracts.md`
- `assets/so-workflow/reference/ao/runtime-behavior.md`
- `assets/so-workflow/reference/document-copy-manifest.json`

## Input Contract

- Preferred input: a rich plan with at least 10 non-empty lines
- Fallback input: a file path to a detailed plan document
- Runtime version authority: the current CI/CD-managed skill package version block; derive `released` versus `beta` from that bound version when needed
- Guide input: directly run `loom.exe --guide` on Windows or `loom --guide` on Unix; it is English-only and returns JSON with `version`, `docs_root`, `guide_path`, `contract_docs_root`, `contract_index_path`, and `builder_template_path`.
- Optional input: runtime source mode (`package-channel` by default, or explicit `repo-src-debug` when debugging this skill inside the current repository and intentionally using current source output)
- Optional input: explicit audit output root

If the request is too short, redirect the user into plan mode or require a detailed plan file before proceeding.

## Fixed Progress And Recovery Contract

Use one request-level task ledger with stable task IDs and statuses `未开始` (not started), `进行中` (in progress), `受阻` (blocked), or `完成` (complete). Every item carries verifiable evidence, or an explicit no-evidence-yet statement, and its next action; completed items say no further action is required. Keep the task set and denominator fixed across phases. Report a progress percentage only against that fixed denominator and state the basis; otherwise show the checklist without a percentage. If scope changes, record and re-baseline the ledger explicitly rather than silently changing the denominator. Execution confidence is a separate estimate, not task completion.

Planners and designers must apply the [live-wait and recovery checklist](./reference/planning-and-validation.md#continuation-planning-and-recovery) before planning a continuation or resuming. Keep candidate generation, compile success, source writeback, and terminal execution as separate milestones.

For a new beta SO workflow, use `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]` to read the exact skill lock, copy the matching Lua template to an external workflow, compile, and start it. If using separate commands, copy the checked-in Lua template once to a fresh external file, then use `loom skill compile` and `loom skill run`. Keep `runtimeBinding` as `rust-so`, bind the exact locked `runtimeVersion`, and set `contractBinding.assetRootPath` to the absolute root that owns the contract file. Keep the checked-in template immutable. Use the existing C# JSON template only for the pinned .NET path, including legacy workflows and same-version .NET fallback. Resume every existing workflow with the same implementation and exact version recorded in that external copy. For Rust workflows, model tool, MCP, agent, and other externally produced results as explicit wait/resume boundaries; do not assume unsupported command kinds execute internally.

The Rust Lua templates keep host operations at explicit wait/resume boundaries: `command.parameters.hostStepKind: "askUser"` requires a real external human response; memory, state update, artifact, tool, MCP, and similar host steps require host-provided results or a documented host path. Do not treat those labels as work the Rust CLI executes implicitly.

## Runtime Flow

0. Classify intent first: business execution versus explicit runtime verification. Lock business-first mode when objectives clearly request business deliverables.
1. Confirm the current skill-bound package version, derive channel from its version shape when needed, and confirm runtime source (`package-channel` or explicit `repo-src-debug`).
2. Prepare runtime:
	- `repo-src-debug`: build Loom Agent Plan-Execution Orchestrator from `src/dotnet/Techne.Loom.AgentOrchestrator`.
	- `package-channel`: acquire and verify the exact package selected by Beta Runtime Selection, safely extract it outside the skill folder, then run its direct apphost `--guide`. No DLL, Roslyn bundle, generated `.deps.json`, or framework startup contract is used.
3. Prove the selected runtime can run the bare `--guide` command, parse its JSON result, and read the returned `guide_path` and `docs_root` before proceeding.
4. Only after that guide result exists, run planning surfaces (`prompt-plan`) and capture required prompt blocks.
5. When creating or revising a workflow, invoke the local workflow-designer subagent and give it the relevant skill files, guide files, plan files, and audit artifacts through relative links.
6. Materialize one external WorkflowInstance copy outside skill paths, record its immutable instance identity and persisted runtime-state/session path, then run `compile` against that exact copy.
7. Run Loom Agent Plan-Execution Orchestrator with that same external WorkflowInstance copy; every later `resume` must reuse its persisted runtime state.
8. On blocked state, use payload signals plus `prompt-replan` to update seam nodes, then `resume` with structured envelope payload.
9. When the current route is confirmed blocked, persist the current workflow state, blocker report, all attempted remedies and their outcomes, and the relevant event/audit references before asking the AO planner to replan.
10. Replan from the retained history by selecting an explicit strategy: continue from the current state, roll back to an unconfirmed design node, redesign from the current state, replace the whole plan, or apply a smallest reversible workaround.
11. Require the planner to return a viable path to the terminal business outcome, including a rollback or workaround path when selected, before resuming execution.
12. Repeat replan/resume until Loom Agent Plan-Execution Orchestrator reaches completed state.
13. Report completion only when Loom Agent Plan-Execution Orchestrator is completed and requested business deliverables are verifiable.

For AO workflow design and AO weave-out planning, prefer existing capable subagents whenever they can already complete the weave-out goal instead of emitting generic agent placeholders.

Operational details for prompt blocks, payload conventions, and blocked-state handling are defined in reference docs.

## Named Agent Resolution

- **Preflight before dispatch:** verify the exact non-empty frontmatter `name`, required inputs and types, every linked contract, and the declared output shape. A filename or summary is not role identity. Resolve the active skill-owned copy first and the matching global installed-skill copy second.
- `agent not found`, unknown agent, a subagent tool with no `agentName` parameter, or a silent default-agent response means that role is not registered. This is a normal host limitation, not a blocker or approval request.
- For a registered exact role, call it directly. Otherwise deliver the full contract inline or `path-only` to a capable writable generic driver. The driver must echo the frontmatter name, follow the contract, and return its output contract. Do not use a read-only driver for authoring, editing, or validation.
- Every dispatch record states the exact name, clickable `.agent.md` link, route (`direct` or `driver-fallback`), delivery mode (`inline` or `path-only`), fallback trigger evidence, and the driver's name echo; never substitute a similarly named role or repository-global prose.
- A HTTP 408, or timeout is a transport failure, not a missing agent. Retry once in `path-only` mode with large inputs passed by path; if it fails again, preserve evidence and block dependent work. Driver fallback does not require user approval.
- Stop only if the exact file is missing or ambiguous or no capable writable driver exists. Otherwise continue with the exact contract and a fixed request ledger.

## Dependency Acquisition Fallback Policy

Read the [complete ordered acquisition policy](./reference/runtime-and-dispatch.md#dependency-acquisition-fallback-policy) before fetching any dependency; it includes the exact-NuGet exception below.

## Exact NuGet Acquisition Completion Rule

Read [the complete acquisition policy](./reference/runtime-and-dispatch.md#dependency-acquisition-fallback-policy) before acquisition. A missing exact package requires download and verification; it is not completion. Use the installed runtime's in-process HTTP API, preserve source-specific integrity checks, and keep policy/publication blockers in a resumable acquisition-pending pause.  For Loom runtime packages, try NuGet first and verify against the exact registration/catalog `packageHash` before extraction; any NuGet request, redirect, hash, extraction or identity failure triggers a pause for explicit human approval before downloading the exact GitHub asset and sibling `.nupkg.sha512`. Without approval, including in unattended runs, keep acquisition resumably pending and do not download the asset. Explicit decline keeps acquisition pending. Never probe other mirrors.

## Workflow Design and Evidence Notes

For phase-sliced workflows, follow [the phase-sliced design contract](./assets/agents/workflow-designer-04-structure.md): use `loom.workflow-skeleton.v1` at 40 or more authored state nodes; run `skeleton-check`, `phase-compile`, `impact`, and `merge` through the same apphost; treat 25 authored state nodes per phase as a soft cap; allow three repair attempts per phase and two post-merge full-compile repair rounds; record `phase_design_evidence`.

When a local workflow-designer reference is missing or unreadable, follow that agent's `Missing Reference Fallback` section before reporting a blocker.

Before adding or changing output projections, use [Producer Output Evidence Discovery](./reference/producer-output-evidence-contract.md).

For artifact delivery, use [Mermaid Artifact Delivery](./reference/mermaid-artifact-delivery.md): keep runtime outcomes `not_emitted`, `runtime_path_only`, and `delivery_failed` distinct from host checks `workspace-relative` and `link_resolvable`.

Dependency acquisition follows the ordered `L0`, `L1`, `L2`, `L3`, `L4`, `L5`, then explicitly human-approved `L6` tiers in the referenced policy; do not jump directly to generic CLI transport.

Generic network CLI tools `Invoke-WebRequest`, `Invoke-RestMethod`, `curl`, `gh`, `wget`, and `BITS` are L6 and require explicit per-operation human approval; follow the [ordered dependency acquisition policy](./reference/runtime-and-dispatch.md#dependency-acquisition-fallback-policy).

Every target skill's `SKILL.md` must carry the conditional `Runtime Documentation References` rule when the target or its declared agent needs AO/SO technical documentation. Resolve English pages only under validated `docs_root` and pass their exact paths through `referencePackManifest`. Optional development-support hashes are generated metadata only; consumers do not calculate, compare, re-attest, freshness-check, or gate on support hashes. Exact package SHA-512 and every artifact hash explicitly required by the target business contract remain mandatory.

## Runtime Acquisition Tiers

Follow the ordered acquisition policy: `L0` local cache, `L1` controlled host fetch, `L2` existing NuGet client, `L3` in-process runtime HTTP, `L4` exact configured GitHub MCP asset, `L5` other approved Host/MCP source, and `L6` user-approved general network CLI. `Invoke-WebRequest`, `Invoke-RestMethod`, `curl`, `gh`, `wget`, and BITS are L6 and require explicit per-operation approval.

## Missing Reference Fallback

For a missing or unreadable skill-local reference, first check its exact relative path in the active skill copy, then the same normalized skill-relative path in a matching user-level installation. Verify the same skill and declared version, record attempted and selected paths, and do not mix copies or replace authoritative runtime guide/schema/demo evidence. If no matching readable copy exists, stop only the dependent work. The workflow designer's [Missing Reference Fallback](assets/agents/loom-plan-execution-workflow-designer.agent.md#missing-reference-fallback) defines the complete lookup.

## Workflow Designer Contract

Before asking for producer data or schema, use the [Producer Output Evidence Contract](./reference/producer-output-evidence-contract.md).

Count only authored state nodes, excluding transitions and synthetic harness nodes. Use whole-workflow design below 40; when there are 40 or more authored state nodes, freeze a `loom.workflow-skeleton.v1` design view and use `skeleton-check`, `phase-compile`, impact analysis, and merge. Keep each phase at or below 25 authored state nodes as a soft cap; allow at most three repair attempts per phase and two post-merge full-compile repair rounds. Return `phase_design_evidence` linked to `phaseDesignEvidence` in the existing `static-contract-review.json`.

## Mermaid Artifact Delivery

Follow [Mermaid Artifact Delivery](./reference/mermaid-artifact-delivery.md): `not_emitted` is host-only continuity; `runtime_path_only` has verified absolute runtime paths but no workspace mirror; `delivery_failed` emits no unverified artifact links. A `workspace-relative` mirror is a separate host/editor action and is usable only when `link_resolvable=true`.

## Reading CLI output

For machine reads of Loom stdout, set `LOOM_NO_COMPAT_HINT=1` on the child process before `--guide`, identity checks, workflow frames, Ask or progress commands. This also works with older pinned sessions. On supporting hosts, `loom --no-compat-hint <command>` is equivalent. Ordinary CLI output starts with the required Skills + Designer version and a link to update the full skill. MCP stdio is unchanged.
