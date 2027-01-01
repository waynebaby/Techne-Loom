# SO Runtime Governance Reference Copy

<!-- loom-document-copy:start -->
- source_document: `tools/linux-x64/docs/en/guides/so-guide-reference-governance.md`
- source_reference_path: `docs/en/guides/so-guide-reference-governance.md`
- source_package_id: `Techne.Loom.Runtime.linux-x64`
- source_package_rid: `linux-x64`
- source_product: `so`
- source_channel: `beta`
- source_version: `0.5.29-beta`
- source_sha256: `9ee819d033c108ae659ea8d317159f941f8f25f6cc77be2de0488baa7d3035f5`
- source_package_sha512: `UT1IUwb1h2oTEHY1/1sOpRq+QLG0x/J8CpQr6mISrMziwHZQnHyrPoykPGQ4KsBbUPDtCUiD0ZcapFYFn66a4g==`
- target_bound_version: `0.5.29-beta`
- content_mode: `full-document`
- artifact_origin: `verified-copy`
- content_authority: `published-package`
- authority_scope: `target-local exact published package copy; fresh published-runtime guide_path remains authoritative`
- refresh_policy: `refresh this copy, its manifest, the node map, and the package lock together when the bound SO version changes`
<!-- loom-document-copy:end -->

This target-local file is the complete SO governance page extracted from the exact published runtime package. It is supporting context, not a replacement for the fresh SO guide.

# SkillOrchestrator Guide: Governance

[Hub](https://github.com/waynebaby/Techne-Loom/blob/b3288f0c44aad2a90506ad752b024ab99fb7f038/docs/en/guides/so-guide.md) | [Flow](https://github.com/waynebaby/Techne-Loom/blob/b3288f0c44aad2a90506ad752b024ab99fb7f038/docs/en/guides/so-guide-flow.md) | [Index](https://github.com/waynebaby/Techne-Loom/blob/b3288f0c44aad2a90506ad752b024ab99fb7f038/docs/en/guides/so-guide-reference.md) | [Root](https://github.com/waynebaby/Techne-Loom/blob/b3288f0c44aad2a90506ad752b024ab99fb7f038/docs/en/README.md) |

<!-- guide-version:start -->
Version: 0.5.29-beta
Build: published package 0.5.29-beta
<!-- guide-version:end -->




















































## Mandatory Loom Skill Orchestrator Governance Rules for Skills Being Enhanced

Apply this section when a skill is being enhanced by `/loom-skill-enhancement` or is already operating under Loom Skill Orchestrator governance. The skill does not need to identify itself as a skill being enhanced before applying these rules. This section does not redefine AO behavior or apply to unrelated workflows.

### Deterministic Transition Contract

Every workflow transition authored or reviewed for that skill must declare all of the following:

- `guardExpression`: an executable boolean predicate evaluated before the transition runs; it proves eligibility from available inputs and must not claim that execution output already exists
- `passExpression`: an executable boolean predicate evaluated after the transition runs; it proves acceptance from declared output evidence and must not merely repeat the guard.
- explicit user-owned versus runtime-owned input ownership
- explicit output evidence paths or output-family declarations
- a blocked route or terminal route when the transition can leave the current state

Reject transition definitions that use descriptive-only prose, an implicit predicate, an unbounded natural-language condition, or the same semantic test for both guard and success. A missing predicate, ownership declaration, or evidence shape is a failed authoring check.

### Boundary Check And Approval Gate (Compulsory)

The skill is forced onto the route under Loom Skill Orchestrator governance. No next step may proceed until it has passed a boundary check on the exact external runtime workflow copy; steps that cross owners additionally require explicit approval or structured continuation for that specific next step:

- A **boundary check** validates every transition before advancing: `guardExpression` proves eligibility from declared evidence, and when leaving the current state, gate predicates use `passExpression` over runtime evidence plus route coverage, seam ownership, strongest-earned blocked outputs, or terminal business-output gates.
- Internal deterministic transitions — `stateUpdate`, `conditionBranch`, `memoryRead`, and native-code/tool steps whose guard/succeed predicates are machine-evaluable — are validated by the boundary check itself; they do not require a separate user approval. Owner-crossing seams DO require explicit continuation: (a) explicit user approval/instruction at `AskUser` seams for declared user-owned fields or decisions, or (b) structured non-human continuation payloads whose literal `skill_hint` plus blocked step kind point to a machine-continuable seam such as `WaitResume`.
- No next step may advance on inferred intent, prose alone, a stale guide result, compile success, an unapproved draft copy, local orchestration, or direct workflow JSON edits — and no transition may claim execution output already exists before its predicates have evaluated.
- If the boundary check fails closed — missing predicates, ownership violations, governance-only evidence, an unapproved route, or a seam without explicit continuation — stop and keep that failed state. Do not fabricate success proof, switch workflow copies mid-chain, claim governed completion from a blocked payload, or substitute local execution.
- Compile-clean is only a boundary-check precondition, never approval to skip further gates. Every transition on the same external runtime copy must pass this gate until final `Done`.

### Default Autonomous Execution And Bounded Recovery

For a bounded skill-enhancement request, default to completing its planning, candidate creation or editing, review, compile, and required enhancement-workflow run/resume to `Done`. Do not pause for ordinary implementation choices; derive runtime versions, paths, and contract facts from the checked-in lock, fresh guide, and repository. This default does not authorize running the skill being enhanced for its separate business purpose.

- Batch known independent user-owned decisions into one structured clarification. Ask only for genuinely missing user-specific business input or required human approval. Respect ownership, approval, and boundary rules; never fabricate a human decision, receipt, or continuation. Keep safe independent work moving when another item is blocked.
- Before building or editing a candidate, confirm the target file set, portable paths (not machine-specific absolute paths), exact version/channel references, and applicable workflow/script contract. Candidate generation is not a source change, and compile success is not enhancement completion.
- After a failure, inspect the preserved evidence and current external workflow state once before acting; do not repeat an unchanged command or guess missing fields. Consolidate known findings into one minimal repair pass and rerun only checks affected by changed inputs. Retain required compile and same-instance public run/resume validation; if a new distinct issue appears, address it from its evidence rather than restarting the full check set.
- Reconcile the final target file set, stale version references, unintended deletions, candidate and compile evidence, and enhancement-workflow status. Report the enhancement as complete only after that same workflow reaches terminal `Done`. Do not execute the enhanced skill's business workflow unless the user requested it.

### Direct Apphost Bootstrap

For every verification of a skill being enhanced, including `/loom-skill-enhancement` self-bootstrap, acquire and validate the exact self-contained SO product/RID package before doing governed work.

1. Read the exact version from the package lock and owning skill's version block; resolve disagreements before continuing.
2. Detect one supported RID from OS, architecture, and Linux libc.
3. Reuse only a valid exact package in the standard NuGet global-packages cache. Otherwise verify the exact NuGet registration SHA-512 or same-version GitHub `.sha512` sidecar.
4. Validate package ID, version, RID, nuspec, manifest, archive safety, apphost, and English guide files before extracting to an external per-run directory.
5. Run the extracted `loom.exe --guide` on Windows or `loom --guide` on Unix as the first runtime operation. Verify the returned version and readable guide path.
6. Use that same apphost for schema/demo, compile, run, resume, and inspection. Keep workflow copies and audit outputs outside skill folders.

Local MCP is optional and may be configured only after the package guide has been captured and verified. It never gates direct apphost execution.

### Expression Contract

The .NET default is **C#** with Roslyn. The .NET compatibility runtime also accepts explicit Lua 5.4. Rust uses Lua 5.4. The root workflow declares `runtimeBinding` and `expressionBinding`; do not add per-node language overrides. The binding includes `language`, `languageVersion`, `contractId`, `contractVersion`, `requiredExpressionCapabilities`, and `compileFeedbackContract: "detailedCompileFeedbackV1"`.

`guardExpression` and `passExpression` use structured `ExpressionDefinition` values with `kind`, `source`, `entryPoint`, and `resultType`. Existing string shorthand is accepted only with an explicit C# binding and is always serialized as an object; Lua source must use the structured form. Legacy `succeedExpression` is rejected and must be explicitly renamed to `passExpression`. Expressions are synchronous predicates; unsupported bindings fail closed. Use the selected language’s documented read-only typed context API rather than implicit bare identifiers.

Every compile emits `ExpressionCompileFeedback` under `detailedCompileFeedbackV1`, including location, source span, stable code/category, severity, actionable message, suggested fix, referenced symbols, compiler identity, resolved form, result type, capabilities, and warnings. Raw compiler text alone is insufficient. The Rust runtime uses the shared Lua engine through its Rust API and the .NET adapter uses that same engine through a versioned C ABI; this does not execute Rust source. Node.js and Python remain adapter routes until they implement the same contract.
### Deterministic Gate Contract

Every gate authored or reviewed for that skill must declare all of the following:

- `passExpression`: a machine-checkable boolean predicate evaluated against the runtime evidence context
- a machine-checkable pass predicate
- required evidence references and output families
- the route coverage that can satisfy the gate
- the strongest-earned blocked gate when the route cannot continue
- the terminal route and business-output gate required before `Done`

Governance-only artifacts cannot satisfy a business-output gate. A route must fail closed when its required evidence, output family, blocked route, or terminal route declaration is missing.

### Explicit Unattended-Mode Contract

An unattended workaround is permitted only for a blocked SO path and only when unattended mode is explicitly declared in the current session. Do not infer unattended mode from an earlier turn. Re-confirm attended versus unattended status at every critical decision boundary.

Before an autonomous workaround, require a structured decision-evidence record showing that expected benefit clearly exceeds risk, the alternatives considered, the smallest reversible change selected, and a rollback plan executable in one step. After the workaround, immediately return to the `loom skill compile`, `loom skill run`, or `loom skill resume` routes on the unified apphost. The post-run acknowledgement request is non-blocking unless the user explicitly requires blocking behavior.

### Weave-Out Citation Contract

Every weave-out or external handoff must return a minimal citation manifest for the documents that caused or support the next action. Do not dump the full context pack or cite every file that was read. Include only the entry document, the necessary workflow or contract files, and the specific guide evidence that controls the decision.

Each citation must contain:

- `path`: a workspace-relative or runtime-output-relative path, never an absolute machine path
- `start_line` and `end_line`: verified 1-based inclusive line numbers from the exact file content used for this weave-out
- `role`: why the cited excerpt is required for the next action

When a guide is involved, cite the actual successful `guide_path` returned by the latest direct `loom.exe --guide` or `loom --guide` JSON result and cite its output line numbers. Citing only the guide source location is insufficient. The command does not export a guide file; if no `guide_path` can be read, identify the failed runtime evidence instead. A weave-out without verified `evidence_references` is incomplete and must not be woven back as successful evidence.

Keep every weave-out response compact: return the next action or decision, the minimal `evidence_references` manifest, and the resume payload contract. Do not repeat the full context-pack inventory.

These rules are mandatory guide requirements during the skill's authoring, review, compile readiness, and governed execution handoff under SO.

### Schema And Demo Export

Use the exact runtime to write the current workflow schema contract and a compile-ready demo as a pair:

```powershell
.\loom.exe skill --schema-demo-output outputs\schema-demo
# On Unix: loom skill --schema-demo-output outputs/schema-demo
```

The .NET C# export is described below. Rust exports `workflow.schema.json`, `workflow.demo.json`, `workflow.input.json`, `contract.json`, `workflow.model.lua`, `workflow.demo.lua` and `workflow.demo.verify.lua`. Use the matching apphost to compile `workflow.demo.json`. The command writes the complete set `workflow.schema.json`, `workflow.demo.json`, `workflow.model.cs`, `workflow.demo.cs`, and `workflow.demo.verify.cs`. The two executable examples are ordinary `.cs` files: pass their paths to `--script-file` and `--verify-script`; no project file or external C# script runtime is required. Use the same runtime to validate the generated demo with `compile --workflow-file <path>`. Keep these generated files outside skill folders unless they are explicitly requested deliverables.

```guide-template
.\loom.exe skill compile --workflow-file my-skill--so-template.json --audit-output outputs/audit
```

`my-skill--so-template.json` is the checked-in source template for the `my-skill` owner. Skill-owned templates and execution copies must declare `ownerSkillSlug` matching the owning skill directory and use `<ownerSkillSlug>--<purpose>.json`; this also applies when upgrading older skills. Designers and compile reject incompatible output names. Generic workflows without a skill owner are not subject to this naming rule. Place `outputs/audit` outside the skill folder.

For `/loom-skill-enhancement` and any skill being enhanced under Loom Skill Orchestrator governance, do not directly edit checked-in workflow JSON as a normal maintenance path. Only when the current direct apphost path is fully blocked and the user explicitly approves a narrow workaround may you make the smallest direct JSON change needed to unblock the next apphost `compile`, `run`, or `resume`, then immediately return to the same published apphost path.

Manual edits to the running external workflow `.json` copy are also last-resort blocked-state emergency workarounds only, not part of the normal workflow-operation path.

For templates for the skill being enhanced under Loom Skill Orchestrator governance, set root `templateKind: so-governed-target-skill` and a root `validation` contract. `compile` validates structural integrity plus route-aware business-output gates, seam ownership, blocked strongest-earned outputs, and done reachability before the workflow may become execution authority.

`compile` also requires every state node to declare a non-empty `workflowPhase`. That field means which stage of the overall workflow the node belongs to, and compile uses it to enforce swimlane-ready authoring instead of treating phase grouping as optional rendering metadata.

If a modification to the skill being enhanced intends that governed workflow to become runnable execution authority, the materialized runtime workflow must be executable through the public `loom.exe skill run` and `loom.exe skill resume` apphost commands. Do not leave the runnable workflow in `Drafting`, and do not depend on private or unavailable built-in tool names that the current public runtime does not expose. If a checked-in workflow JSON is only a draft or compile-review source template, label it that way explicitly and do not present it as directly runnable.

For wording discipline, treat guide refresh, checked-in asset authoring, and compile validation as intermediate milestones rather than normal completion states. For full-delivery governed slices, stable completion wording should describe a skill being enhanced under Loom Skill Orchestrator governance whose official execution surface is direct apphost `run` and `resume` against a materialized runtime workflow copy, and whose governed run has actually reached final `Done`.

Compile also writes `workflow.analysis.json` beside `workflow.mermaid.md`, `workflow.html`, and `workflow.json`. Use that analysis artifact to review control-flow structures before execution: branches, switch-like groups, loops, requested inputs, published output families, user seams, runtime seams, and gate coverage.

```guide-template
.\loom.exe skill run --workflow-file my-skill--workflow.current.json --context-file context.json --audit-output outputs/audit
```
```

`my-skill--workflow.current.json` is a mutable runtime copy created outside the skill folder. Do not point `--workflow-file` back at `<target-skill-root>/assets/so-workflow/`, and do not place `outputs/audit` there either. Create a fresh runtime copy when starting a new official run chain, then keep resume on that same persisted runtime copy and retain its `caseId` and `runId` instead of rebuilding it from checked-in source assets.

```guide-template
{
  "transition_id": "transition.ask",
  "correlation_key": null,
  "payload": {
    "answer": "approved"
  }
}
```

```guide-template
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --result-file external-step-result.json
```
```

Resume continues against the same external runtime copy, not the checked-in source template.

```guide-checklist
- workflow JSON is materialized before execution
- checked-in source template stays clean; run/resume target an external mutable workflow copy such as `my-skill--workflow.current.json`
- every new official run chain starts from a fresh external workflow execution file copied from checked-in source assets
- resume stays on the same persisted runtime workflow copy from that run chain
- direct workflow JSON edits are not a normal governance path; blocked-state emergency workarounds require explicit user approval and immediate return to the direct SO apphost
- audit outputs also stay outside the skill folder
- compile writes Mermaid Markdown, HTML, workflow backup, and workflow analysis validation outputs before execution handoff
- for templates for the skill being enhanced under Loom Skill Orchestrator governance, compile also requires a root validation contract, route-aware business-output gates, strongest-earned blocked-output declarations, and ownership-safe seams
- for modifications to the skill being enhanced, runtime-ready evidence and fresh-guide evidence should be modeled explicitly before any downstream planning, authoring, validation, compile, run, or resume steps
- if re-enhancement review inspects checked-in assets, those inspection nodes must load real file snapshots before any gap-review subagent consumes them
- file-backed checked-in-asset inspection must declare an explicit asset root of the skill being enhanced and must reject absolute paths or traversal that escapes that root
- if a governed workflow is presented as runnable execution authority, its materialized runtime copy must execute through the public direct SO apphost `run` path rather than merely compile cleanly
- once a skill being enhanced has switched into Loom Skill Orchestrator governance, stable wording should identify the direct SO apphost `run` and `resume` commands against a runtime workflow copy as its official execution surface
- if a creation or re-enhancement slice has not yet produced a real public run/resume chain to final `Done`, describe it as an in-progress or blocked enhancement slice rather than a normal governed completion state
- when a workflow route uses runtime-owned completion manifests to reference checked-in source deliverables, the route contract should declare both the checked-in source deliverable output families and the runtime-owned completion-manifest output family explicitly so done reachability does not collapse into governance-only evidence
- governed completion must cite a boundary-check/approval-gate trail covering every transition on the same external runtime copy: gate predicates checked, seam ownership verified, route coverage confirmed, and the explicit approval or structured non-human continuation that allowed each next step
- step kinds are explicit
- local tools are deterministic
- memory extraction is defined or derivable
- caller can send structured external results back
```

### Exact RID Package Cache And Verified Audit Reuse

Read the exact SO runtime version from the lock and detect one supported OS/architecture/libc RID. Reuse only a valid exact package from the standard NuGet global-packages cache. Otherwise acquire that exact product/RID package and verify the NuGet registration SHA-512 or same-version GitHub `.sha512` sidecar. Before extraction, validate package identity, nuspec, manifest, archive safety, apphost, and English guide files. Do not use a floating version, resolver descriptor, framework-dependent DLL, or Loom-specific cache/lock.

For invocation-level reuse, SO compares a stable workflow graph/configuration projection and rejects structural drift. It compares the source Mermaid/HTML with the current render; exact matches are copied, while changed renders are regenerated from the current instance. The step always writes a fresh `workflow.json` for the current runtime instance and, when available, fresh `workflow.analysis.json` and `workflow.dataflow.json`; `audit-reuse.json` records copied and replaced file names.

```guide-template
.\loom.exe skill copy-audit-step --source-step outputs/audit/wf-source/step-0001-compiled --workflow-id current-run --sequence 2 --action reused-compiled --audit-output outputs/audit --reason "Workflow and render inputs were verified unchanged." --verified-by reviewer-id
```

This copies the required Mermaid, HTML, and workflow JSON files plus optional analysis/dataflow/summary files, verifies SHA-256 values, rejects destination collisions, and writes `audit-reuse.json`. It is audit presentation continuity only. It does not advance a workflow, append runtime events, evaluate gates, or create official `run`/`resume` evidence; those operations remain mandatory on the same runtime workflow copy. When presenting the Mermaid artifact in chat, use a Mermaid card-display tool when one is available by passing the existing file path directly; otherwise use a direct clickable Markdown file link and repeat it when the render is unchanged.
