# Review And Evidence Contract

Read this file before planning, workflow-designer dispatch, batch review, repair, final evidence collection, or completion reporting.

User-facing progress, blocked, error, and completion text must use plain words in the current interaction language. Never use workflow-only labels such as `FPx`, `xxx_preflight_xxx`, node IDs, gate IDs, or internal field names as the explanation; keep exact identifiers in technical details or evidence only.

## Enhancement Acceptance And Business Release

- **Skill upgrade.** Verify the requested file changes, required checks, evidence and genuine enhancement approvals. Completion requires the original enhancement workflow to reach final `Done` through public `run`/`resume`. Do not require a live case, production artifact, business audit or business approval solely because a future target run will need it.
- **Target business release.** Enhancement approval authorizes neither target business execution nor release. Run the business process only when explicitly requested. If real business outputs are exercised, enforce all applicable target checks. Release requires that run's real audit trail, outputs and required human approvals.

The current template reuses the absolute `workflow_file` from the first execution event as `workflow_runtime_copy_json`. Preserve the same apphost, instance, case, run and event history. Never start a replacement run to satisfy this step. Assess older sessions against their saved contract and record migration issues separately.

### Isolated Release Checks

For each affected business gate, verify that it exists and exercise its actual decision logic under [synthetic scenario isolation](#synthetic-scenario-evidence). Keep other prerequisites satisfied and disable external effects. For each applicable case, require the documented block or wait before release.

1. Omit required evidence or supply an incomplete mapping. Verify the gate stops for that specific gap.
2. Supply complete evidence and withhold a required approval. Verify the gate stops for that missing approval.

Record the observed reason and verify that no release action was reached. An unrelated failure or a disabled publisher alone proves nothing about the gate. Isolated results prove only the behavior exercised. They cannot establish a business audit, runtime receipt, human approval or release. Keep these tests separate from the original enhancement instance.

### Missing Evidence

Before treating missing evidence as an enhancement blocker, identify the owning workflow and cite the applicable requirement. Name either the changed behavior that depends on the evidence or the mandatory enhancement check that requires it. Explain which decision is blocked and when the evidence is due. Retain each original report and link the disposition and reasoning to its evidence. Never rewrite a blocked report as a pass. Use the existing evidence and disposition fields.

- Keep required enhancement gaps, unresolved dependencies and actual regressions blocking for the affected decision. Record excluded business-only checks and unavailable tests, including physical-machine tests, as `not run` with a reason. Never count them as passed. Missing, failed or inconclusive results for required checks block acceptance. An absent out-of-scope business record alone does not.
- For any field used by the change or a mandatory check, including a CDD completion-manifest field, [trace the producer](producer-output-evidence-contract.md), payload shape and mapping to the consumer on each required route. If proof is insufficient, keep the dependent decision blocked and use `needs_validation` in the aggregate. Never infer an alias or type from a name. Record unrelated unknowns with reasons and leave them outside the blocking scope.

## Guide Hub Structure

The repository source SO guide pages live under `docs/en/guides/` and are packaged recursively. The source-tree path is for repository maintenance only; at runtime, use the absolute `docs_root` and `guide_path` returned by the exact apphost's successful `--guide` result, as described in `reference/so-skill-reference.md`. This skill publishes no SO guide files.
The exact unified Loom runtime package version is the skill package version block in `SKILL.md`; the publish workflows refresh only that block.


- Released package index: `reference/packages.released.md`
- Beta package index: `reference/packages.beta.md`
- Target-local SO reference copies, when present, are optional supplements only; they are not required for bootstrap, inspection, or runtime authority.
- The optional copy manifest is informational; do not make support hashes or copied-document provenance a readiness gate.
- Repository SO guide source: `docs/en/guides/so-guide.md`; the runtime entry is the exact absolute `guide_path` returned by the selected apphost.
- Do not add or publish any SO guide file under this skill; use `reference/so-skill-reference.md` for package acquisition and the fresh guide returned by direct `loom.exe --guide` on Windows or `loom --guide` on Unix for version-specific authority.
- Workflow designer subagent: `assets/agents/loom-skill-enhancement-workflow-designer.agent.md`
- Optional MCP support: MCP is not used for package startup or guide retrieval. A later step may configure local MCP from the running apphost identity when that step benefits from MCP tools.
- Reusable weave-out subagents:
	- `assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md`
	- `assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md`
	- `assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md`
	- Re-enhancement strategy reviewer: `assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md`
	- `assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md`
	- `assets/agents/loom-skill-enhancement-review-fix-loop.agent.md`
- `assets/agents/loom-skill-enhancement-review-findings-aggregator.agent.md`
	- `assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md`
	- `assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md`
	- `assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md`
- Authority operation: directly run `loom.exe --guide` on Windows or `loom --guide` on Unix; parse its JSON result and read the returned `guide_path` first, then inspect `docs_root` only when necessary.

### Scope-First Review Plan

Before any broad review, repair, validation, or run, inspect the actual changed-file inventory and request. Record the changed files, affected behavior boundaries and dependencies, risk rationale, and every mandatory approval or completion gate in the existing bounded `review_plan_md`. The plan must precede broad review or execution and select the smallest check set that can establish the requested outcome. For each selected check, name its target, reason, evidence producer, and expected result. Also list evidence to reuse with its current input/source snapshot, exact runtime version when relevant, dependency basis, and reason it remains valid; identify the specific input, snapshot, runtime, or dependency change that would invalidate it. If a digest is available, it may support snapshot comparison, but optional development-support hashes are not freshness gates. List excluded checks with a brief scope reason. Keep unbounded evidence in external files; the context plan is a bounded selection record, not a review report.

Match checks to the change: documentation or wording changes need the relevant document review and link checks; field, schema, or contract changes need affected type, producer, consumer, and test checks; workflow topology, routing, gates, or wait/recovery changes need the corresponding graph, dataflow, compile, and affected-scenario checks. Run an end-to-end chain only when the changed behavior, requested deliverable, or active contract requires it. Compile, static analysis, and design checks prove only their own scope and do not replace required public `run`/`resume`, approval, or terminal checks.

### Actionable Findings And Bounded Repair

Every finding must identify its kind (`defect` or `recommendation`), severity (`critical`, `high`, `medium`, or `low`), exact evidence (file and line or structured evidence path, with a matching quote or observation), affected file or behavior, `blocking` status and reason, smallest recommended change, and validation required after repair. Keep defect severity separate from blocking status. A recommendation outside the authorized scope is non-blocking, includes why it is not being changed, and must not expand the current task. Implement confirmed, well-evidenced in-scope defects with clear repair boundaries in one coordinated minimal batch. Preserve a genuine decision gate when behavior is uncertain or user-visible semantics would change.

Default to one scoped review aggregation and one coordinated repair pass. Start another cycle only if a repair reveals a new defect, targeted validation fails, or risk materially changes. Deduplicate findings during one aggregation. Parallelize only selected reviews with genuinely distinct, independently verifiable targets. After repair, rerun only checks invalidated by changed inputs/files or their direct dependencies; every repeated check must name that cause. Keep required approval and terminal-state gates intact.

### Shared Context And Batch Verification

### Parallel Fan-Out And Interactive Subsessions

During planning, enumerate independent tasks and prefer a fan-out group when its branches are dependency-free, isolated, fit available concurrency capacity, and the host can concurrently dispatch them. Use bounded batches at lower capacity; serialize dependent, shared-state, or unisolatable work. Keep `firstPass` for ordered work. If the host cannot dispatch concurrently, state that limitation and execute serially while preserving the selected completion semantics. Select the strategy by documented response/pass/join semantics and use disjoint output paths; do not promise a speedup.

For multi-turn planning, authoring, repair, or validation, prefer a host-provided interactive subsession that supports back-and-forth and the role capabilities over a read-only subagent. Reserve read-only agents for bounded, independent, one-shot inspection or review that needs no follow-up or changes. When interactive subsessions are unavailable, use the exact declared role or a capable writable driver; never route write or validation work to a read-only agent. Preserve the role contract, approval gates, and output isolation. A workflow `TransitionGroup` selects concurrent external work; it does not create host sessions or guarantee concurrent host dispatch.

When authoring or enhancing a skill, propagate this decision rule into the target `SKILL.md`, relevant local planner/designer `.agent.md` contracts, and workflow-authoring hints. Have pre/post Markdown review verify those files; if a target has no such roles or parallelizable workflow, record a concrete not-applicable reason. Do not copy Loom-specific wire values into an unrelated target contract.

Build one bounded shared review context after the scope plan, exact package validation, and fresh direct-apphost guide capture. Include the checked-in snapshots and evidence needed by selected checks, a source manifest, package/hash/RID/extraction evidence, guide/schema/runtime references, and the same external workflow-copy identity. Do not inventory or review unrelated subsystems merely because they exist. A `context_hash` may be recorded only as optional generated metadata; consumers do not require, calculate, compare, re-attest, freshness-check, or gate on it. Independent reviewers consume the shared context by reference without rebuilding or widening it. Reuse earlier evidence only when its source snapshots, inputs, exact runtime/version where relevant, and dependencies still match.

Use an explicit `TransitionGroup` with `strategy: whenAllPass` only for selected, independent external `SubagentCall` reviews and validations that share one join state. Preserve the existing complete-result accounting: each expected transition returns exactly one result, and a retained reviewer whose area is outside `review_plan_md` returns an explicit `not_applicable` disposition and reason without inspecting unrelated sources. A missing or duplicate result fails closed. Keep synchronous mutations and ordered checks in separate serial groups. Legacy wire value `all` must be migrated and must not be authored.

After the pre-repair batch, aggregate once, preserve all actionable findings and dispositions, and apply one coordinated repair; do not launch one rewrite per finding. The post-fix batch checks only selected areas whose files or inputs changed and their proven direct dependents; unchanged results may be reused only with exact evidence that the source snapshots, inputs, runtime/version, and dependencies still match. Every repeated check identifies the changed input, invalidated evidence, failed dependency, or contract requirement. Aggregate post-fix results once, then run only the serial structural, compile, semantic, and runtime checks required by the changed behavior and active contract before official run/resume continuation. The active contract's genuine approval and final-state gates are never optional.

This batching policy belongs to skill enhancement planning and delivery governance. It is not a generic AO/SO runtime Review engine and does not change AO behavior.

### Synthetic Scenario Evidence

Plan synthetic cases as independent scenarios, not as worker slots. Before execution, record dependency edges, state/artifact isolation, and resource/concurrency limits. Independent scenarios that can run safely and fit available capacity must run in parallel; use bounded parallel batches when capacity is lower than the independent scenario count. Serialize dependency-linked cases and cases with shared mutable state that cannot be isolated.

Retain a separate scenario-level record in the existing test/review evidence: scenario ID, synthetic input, expected outcome, pass condition, actual observed evidence, independent verdict, and synthetic designation. Do not create a separate scenario template. A synthetic pass cannot replace real business validation, a real external-system result, authorization, or human approval. A worker result or aggregate alone does not prove each scenario passed. Only in an explicitly isolated connectivity test may clearly marked synthetic approval/review inputs pass through a supported test path to exercise routing. Isolation requires a dedicated test workflow copy, case/run state, session/store, and artifact root; no live business data, external side effects, or consequential actions. Synthetic labels are required on every input and result. This meets only the enhancement submission connectivity-test criterion; all other requirements still apply. It is not genuine approval, authorization, review, or business evidence, cannot satisfy official gates, and must never be used to fabricate a workflow receipt.

Collect every expected result in a batch before one aggregation, then make one coordinated repair pass. Rerun only checks whose files or inputs changed and their proven dependents; do not repeat unchanged checks for reassurance. Diagnose failures, preserve unresolved evidence, and avoid unbounded retries. Parallelism can reduce wall-clock time only when startup, coordination, and resource contention do not dominate; do not promise a universal speedup.
### Autonomous Enhancement Evidence

Unless the user asks for planning or analysis only, continue a bounded enhancement through planning, candidate work, evidence-based repair, review, required validation, and the required public `loom skill run`/`resume` chain to `Done`. Derive routine facts from contracts, exact locks, fresh guide evidence, and source. Combine genuine user-owned decisions into one structured ask where feasible.

Keep candidate generation, candidate compilation, checked-in source writeback, and end-to-end run/resume as distinct evidence states. Before writeback, verify repository-portable paths and exact runtime/version agreement; a machine-specific absolute path must not enter checked-in skill content.

Diagnose failures before retrying, never repeat an unchanged failed action, bound repair passes, and rerun only checks affected by changed inputs/files and their proven dependents. Before completion, reconcile intended targets, active legacy references, unexpected deletions, candidate/source equality, and compile/run status. Skill enhancement alone does not authorize running the skill being enhanced's business process or committing/pushing.

### Contract-First Run/Resume Recovery

Before each public `run` or `resume`, inspect the same persisted external workflow copy and current state. For an active wait, read the exact current `transition_id`, applicable current `wait_id` for fan-out, `resumeOutputKey`, `requiredInputs`, JSON and container types, nullability, ownership, relevant `context_fields` types, `outputPath`, and `outputBindings`. Construct the envelope and payload to that contract, then validate the complete payload locally before submission. Preserve declared sibling fields and shapes; do not flatten, rename, or substitute wrong-typed summaries. Keep complete review evidence in external files and place only contract-required values or references in context.

After a failed run or resume, preserve the runtime diagnostic and inspect saved events, persisted state, active wait, submitted payload, and `caseId`/`runId` before acting. Do not retry an unchanged action or payload. Correct a demonstrated cause first; if the runtime requires a fresh lineage, reuse static evidence only when its source snapshots, inputs, exact runtime/version, and dependencies still match, and invalidate only affected evidence. Never fabricate approval, report blocked or failed state as success, or claim final `Done` from compile alone.

### Workflow Baseline

- Enter plan mode before editing deliverables of the skill being enhanced.
- When creating or revising workflow templates, invoke the local workflow-designer subagent with relative-link context, not a freeform generic agent.
- When a route names a specific local or skill being enhanced `.agent.md` file, treat that exact file as the only authoritative subagent contract. Do not require a mirror into `.github/agents/`, user-profile agent roots, or other discoverable agent folders before use.
- Every dispatch must show both the exact agent name declared in that file's frontmatter and a clickable Markdown link to the same `.agent.md`; names or paths alone are insufficient.
- Before dispatch, compare the exact frontmatter name with the host's registered agent list. Treat `agent not found`, an unknown agent, a subagent tool with no `agentName` parameter, or a silent default-agent response as not registered. Do not stop or ask for approval merely because registration is missing; driver fallback does not require user approval. Resolve the file from the current skill/workspace copy first and its matching global installed-skill copy second, then dispatch a capable non-read-only registered general-purpose agent as driver with either the complete file content inline or a path-only reference (no hash) that the driver must read in full and confirm by echoing the frontmatter name. Pass all required inputs/reference context, large ones by path. A 408, request-size error, or timeout is a transport failure: retry once in path-only mode. Stop only when the file is absent/ambiguous or no capable driver exists.
- Require every skill being enhanced to state this fallback in its own `SKILL.md` and use name-plus-link on every subagent invocation in its instructions and workflow dispatches.
- If the exact name is registered, invoke it directly while keeping the named `.agent.md` file as the authority; otherwise use the driver route above in the same step.
- Do not replace a named `.agent.md` route with a freeform approximate role, a repository-global prompt, or an ad hoc summary of the intended subagent behavior.
- Analyze inputs, outputs, branches, loops, seams, gates, and expected evidence.
- Generate the workflow template JSON first, then compile it.
- Keep the workflow template JSON as the authority.
- Repeat a user confirmation loop by updating the template or its source planning inputs and recompiling.
- For templates for the skill being enhanced that declare root `templateKind: so-governed-target-skill`, also declare a root `validation` contract with `gates`, `routes`, `declaredUserOwnedFields`, and `reservedRuntimeOwnedFields`.
- When full delivery of a workflow with root `templateKind: so-governed-target-skill` is authorized, execute that workflow's materialized copy through the same published apphost (`loom.exe skill run` on Windows or `loom skill run` on Unix) and corresponding `resume` command until final `Done`. For upgrade acceptance, follow the original enhancement workflow. A target business run requires separate authorization. Do not leave the runnable copy in `Drafting` or depend on private or unavailable built-in tool names.
- If a checked-in workflow JSON is only a draft or compile-review source template, label it explicitly as source-only and do not present it as directly runnable.
- When `MemoryRead` inspects checked-in assets of the skill being enhanced, it must load real file snapshots from an explicit asset root of the skill being enhanced and must reject absolute paths or traversal outside that root.
- Never author a node whose purpose says or implies `run a multistep plan`.
- For weave-out design, prefer existing capable subagents whenever they can already complete the goal instead of emitting generic agent placeholders.
- If an enhancement of the skill being enhanced weave-out is clearly reusable and benefits from a dedicated subagent, recommend creating a detailed `{target-skill-name}-{task-name}.agent.md` under `{skill-folder}/assets/`, route future workflow nodes to that subagent explicitly, add a relative-link reference to that file in the target `SKILL.md`, and reference the same relative path in the workflow template JSON weave-out hints or equivalent `skill_hint` guidance.
- For any local subagent for the skill being enhanced route introduced under `{skill-folder}/assets/`, the skill being enhanced must treat that exact `.agent.md` file as the subagent's authority source during both documentation handoff and runtime invocation. Resolution should test the the repository of the skill being enhanced/workspace copy first and the corresponding global installed-skill copy second before failing.

### Required Outputs

- bound runtime version confirmation plus derived channel evidence
- runtime-ready evidence for the selected published SO bundle before downstream work
- Runtime evidence from the same external workflow copy: exact package ID/version/RID, source and verified SHA-512, nuspec/manifest/archive checks, extraction path/result, direct apphost path, and fresh readable guide result. MCP registration and handshake evidence are optional and only apply to a later step that actually uses MCP.
- Windows package-channel runtime acquisition evidence when PowerShell 5.1 is involved: ZIP-based `.nupkg` extraction path, HTTP probe mode, and fail-fast proof when extraction or guide generation fails.
- package index links
- guide surface references
- guide hub, flow, and reference paths, with the fixed `guide_path` hub kept at or below 200 lines
- target `SKILL.md` workflow-file language wording that requires English as the canonical information carrier for workflow-owned schema and control metadata, while preserving source/request-language user and business payloads
- target `SKILL.md` and any target-local workflow-authoring agent prompt or workflow hint must require `Build(WorkflowScriptInput)` for new workflows and `Edit(WorkflowInstance, WorkflowScriptInput)` for revisions under an explicit root binding, with the owning apphost reading external JSON and writing the canonical candidate; no full workflow JSON in prompts/scripts or script file I/O. New beta enhancement requires Rust and Lua 5.4. Retain C# for an existing .NET binding. Explicitly apply this rule when the skill modifies its own workflow or makes future workflow revisions, without changing unrelated domain business prompts; direct JSON edits remain blocked-state-only, user-approved emergency workarounds.
- target `SKILL.md` execution-status wording for both creation and update slices stating that direct apphost compile is validation only, the governed success path uses `loom.exe skill run`/`resume` on Windows or `loom skill run`/`resume` on Unix until final `Done`, and completion cannot be claimed before that same-copy chain finishes
- target `SKILL.md` progress-report wording requiring localized execution-confidence and estimated-overall-progress percentage headings after each post-execution update, in that order and each with a short reason; define confidence as likelihood of successful completion and progress as approximate completion of the whole request, ground both in verified evidence, and state that neither replaces required completion evidence or the final `Done` state
- target `SKILL.md` per-execution progress-log wording requiring a complete Markdown entry file and the selected Loom apphost's built-in `progress append --entry-file <entry-file> --output-root <execution-output-root>` command; resolve the output root before invocation and require it to exist. Require UTC and local timestamps with numeric offset and OS timezone ID, state that the command reads only the entry file and append-writes the target, returns its full file URL, forbid reading or inspecting the existing target, and require failure reporting plus a pause without runtime-state mutation. The target skill must not bundle progress-report scripts.
- target `SKILL.md`, user-facing subagent prompts, failure guidance, and workflow hints requiring the AO/SO report as four Markdown link-plus-`text`-fence pairs (Mermaid, HTML, Analysis, Dataflow) in that order. Each title must link to a complete local file URL the active host has verified it can open, in the standard three-slash form (`file://` plus an empty authority plus the absolute path): Windows `file:///C:/...`, Linux/macOS `file:///...`. Drive-letter case is insignificant and the two-slash `file://C:/...` form is invalid; encode spaces as %20 and repeat the identical encoded URL in the following fence. Require a verified mirror and its encoded file URL only when the original URL cannot be opened. Never include literal spaces in the URL, omit the scheme, truncate the URL, use a bare code fence instead of a link, or reuse an unverified stale address; if no URL opens, require delivery-failure guidance without links.
- target `SKILL.md` runtime hardening wording that forbids pseudo-success preflight/guide records and requires ZIP-based `.nupkg` extraction on Windows PowerShell 5.1 package-channel restores
- per-run plan output path; an optional generated hash may accompany it as metadata, but consumers do not require or compare it as a validity, freshness, or revision gate (runtime-owned; not a stable skill being enhanced asset)
- workflow template path
- workflow-designer subagent dispatch record with exact declared agent name, clickable `.agent.md` link, dispatch route used (`direct` or `driver-fallback`), delivery mode (`inline` or `path-only`), fallback trigger evidence, the driver's name echo, and relative-link context set
- evidence that the skill being enhanced's `SKILL.md` includes the named-agent fallback and every subagent invocation supplies the exact name plus the matching `.agent.md` link
- weave-out suitability review that checks whether every current weave-out should become a dedicated local `{skillname}-{taskname}.agent.md`
- local subagent for the skill being enhanced definition paths created or refreshed under `assets/`
- `SKILL.md` and reference-doc relative-link updates for any newly required local weave-out subagent for the skill being enhanced
- re-enhancement template-change strategy and conflict evidence, including the selected strategy and old-template/current-requirements input mapping
- `shared_review_context`, `aggregated_reenhancement_findings`, and `aggregated_plan_findings` produced from one bounded context and complete independent review batches
- `aggregated_review_findings` and `batch_repair_evidence` accounting for every original finding, its disposition and rationale, the coordinated changes for accepted defects, and any unresolved blockers
- `aggregated_post_fix_validation` and `serial_validation_evidence` proving that all post-fix validators returned before the final ordered validation stage
- workflow analysis report
- Keep the successful same-host compile response and audit directory. On Rust, capture native `workflow.compile-feedback.json` with `loom skill compile --workflow-file <candidate> --operation-id workflow --audit-output <fresh-directory> --output-format rust-v1`. Check `runtime`, `workflowPath`, `product`, `status` and `diagnostics` against that candidate. Use the selected apphost's version evidence. On existing .NET sessions retain `workflow.compile-feedback.v1` including counts and phase blockers. Never invent fields from a different host. Candidate hashes are optional development metadata.
- Verified real output paths for workflow, feedback, analysis, dataflow, Mermaid, and HTML artifacts, including paths outside the Git worktree or ignored workspace mirrors.
- compiled Mermaid
- node-to-file or node-to-artifact map
- package lock metadata split into:
	- checked-in lock reference target
    - exact package version, channel, product/RID identity, and integrity evidence
	- runtime-owned completion-manifest reference to the checked-in lock asset
- checked-in skill-markdown governance outcome split into:
	- checked-in skill-markdown target path
	- governed evidence that the checked-in skill markdown is the source deliverable for this slice
	- runtime-owned completion-manifest reference to that checked-in source asset
- boundary-check/approval-gate trail covering every governed transition on the same external runtime copy, including the gate predicates checked (bound to concrete output fields and instance), seam ownership verified, route coverage confirmed, and the explicit approval or structured non-human continuation that allowed each next step
- target-deliverable-change evidence for terminal completion: `completion_by_target_skill_changes` or file/diff evidence showing the requested checked-in deliverables were created or modified, not merely present as paths
- fixed governance verdict and evidence checklist surface carried by the runtime-owned completion manifest, including the verdict rule, current status and node, whether final `Done` was reached, any missing evidence, the next action, and explicit mappings back to the existing runtime-owned evidence families instead of a parallel completion schema or a terminal self-certification surface
- runtime audit artifact links
- After every Skill-route apphost call or audit-producing step, including `loom.exe skill` and `loom skill` calls, follow [Mermaid artifact delivery](mermaid-artifact-delivery.md): read the actual `audit_artifacts.mermaid_file` and `audit_artifacts.html_file`, verify existence and readability, and never guess an audit path. User-facing reports must always use the fixed Mermaid, HTML, Analysis, and Dataflow link-and-fence pairs with complete absolute verified runtime addresses, even when `--workspace-root` is supplied. If the card tool is available, pass `card_input_file` directly to it without asking another agent to return the file contents; a card is not proof of artifact delivery. A verified `workspace_relative_mermaid_file` or `workspace_relative_html_file` may be used only for a separate editor-open action and must not replace or be appended to the report. When no fresh render exists, repeat only a previously verified absolute report set and state that the render is unchanged; if none exists, report the missing evidence and next action without links. On `delivery_failed`, report the failure and do not emit a guessed link.

### Governance

- Exclusive Loom Skill Orchestrator governance mode uses Loom Skill Orchestrator as the only official execution authority.
- Every skill being enhanced under Loom Skill Orchestrator governance is forced onto the route under Loom Skill Orchestrator governance: no transition may advance without passing a boundary check on the exact external runtime copy, then receiving explicit approval or structured continuation instruction for that next step. There is no autonomous shortcut off this route.
- For any skill being enhanced under Loom Skill Orchestrator governance, execution authority must come from published SO package artifacts for the chosen channel. Do not normalize repository-source builds or manually assembled binaries into the default workflow-operation path.
- For both new skill-being-enhanced creation slices and update or re-enhancement slices, do not present guide refresh, checked-in asset creation, workflow-template authoring, or direct apphost compile success as governed completion or official governed run evidence by themselves.
- AskUser seams may request only declared user-owned fields or decisions.
- Runtime-owned facts and artifact paths belong to runtime-owned seams such as `WaitResume`.
- Route-aware terminal and blocked business-output gates are required for governed routes. Apply them to the outputs of the workflow being executed. During enhancement, verify the target gates under [isolated release checks](#isolated-release-checks). The target's live release records belong to its own business run.
- Gate predicates must bind the declared required output fields explicitly — non-empty values, success/passed state, and belonging to the current workflow instance — not a single aggregate flag such as `gate_outputs_present == true`. A gate that only checks an aggregate boolean cannot prove its listed evidence exists.
- Official runnable route guards after review-fix must require both `review_fix_loop_evidence != null` AND `commit_report_ready.status == 'ready'`, with explicit blocked/needs-validation stop or wait paths when readiness is not proven. A non-empty evidence object alone must never authorize the official run chain.
- For enhancement, terminal business-output gates before final `Done` must include both a boundary-check/approval-gate trail covering every transition on the same external runtime copy and concrete target-deliverable-change evidence (`completion_by_target_skill_changes` or file/diff evidence for the requested checked-in deliverables). Checked-in asset path existence alone cannot satisfy a business-output gate.
- Before downstream planning, authoring, validation, compile, run, or resume, require exact package identity/hash/manifest/archive validation, safe extraction, apphost readiness, and a fresh readable guide result. No bounded MCP or CLI fragment inspection is a bootstrap prerequisite.
- Compile success alone cannot establish completion of the authorized workflow. Its materialized copy must execute through the exact published apphost.
- For the authorized workflow, continue from compile review to direct apphost `run` and use direct apphost `resume` for its blocked intake or `AskUser` seams until final `Done`. Enforce each boundary check and required approval on that instance. Apply [the acceptance boundary](#enhancement-acceptance-and-business-release) when assessing a target's business gates.
- Do not keep `compile-only`, `compile-ready governance integration`, or `official run evidence pending` as supported completion outcomes for full-delivery governed enhancement slices unless the user has explicitly changed the slice contract before implementation begins.
- File-backed checked-in asset inspection must stay rooted under the declared asset root of the skill being enhanced and must not degrade into placeholder context-copy review.
- Before completion, review every current weave-out and decide whether it should be implemented as a dedicated local subagent for the skill being enhanced under `assets/{skillname}-{taskname}.agent.md`; when the answer is yes, create or refresh that subagent file and add the relative-link reference in the target `SKILL.md` and reference docs for the skill being enhanced before the workflow can complete.
- Before completion, the review-fix loop must build one shared bounded context, run independent reviews as a complete `whenAllPass` batch, aggregate every finding before one coordinated repair, run a complete external `whenAllPass` post-fix validation batch, and finish with serial validation; compile-clean or one returned subagent result is insufficient.
- Before completion, run an explicit review-skill -> fix-skill loop on the skill being enhanced, then prepare commit-and-report-ready evidence for the final handoff instead of stopping immediately after template compile or first-pass edits.
- When a slice still uses checked-in source assets as the authoritative business deliverables, the governed route must name those checked-in assets explicitly as done outputs and must emit a runtime-owned completion manifest that references them instead of pretending runtime-owned temporary files replaced them.
- The runtime-owned completion manifest is the fixed governance verdict and evidence checklist surface for final completion handoff. Reuse the existing runtime-owned evidence families for that verdict surface instead of introducing a parallel completion schema, and do not let the terminal manifest step invent its own replacement route-proof evidence.
- Completion requires requested deliverables of the skill being enhanced to be created or modified.
- Post-run workaround reminders are non-blocking by default: highlight the decision report path and key risk summary, request explicit user acknowledgement, and keep execution continuity unless the user overrides with a blocking policy.

## Workflow Designer Reference Pack

Before dispatching `assets/agents/loom-skill-enhancement-workflow-designer.agent.md`, the caller must provide a bounded `referencePackManifest` and fresh `schemaDemoInput` from the exact SO runtime after exact package validation and fresh direct-apphost guide capture. The pack must include the successful guide JSON and returned guide file, same-runtime schema/demo/demo compile audit, target contract and requirements, current workflow source, current package lock, applicable `AGENTS.md`, and latest compile feedback when revising. Every entry carries a normalized path, exact runtime version, authority role, read status, and validation result; `sha256` may be recorded only as optional generated metadata. During consumption, do not calculate, compare, re-attest, freshness-check, or gate on development-support hashes. An older workflow is `previous_runnable_reference` only and requires a version/path/copy-time/difference/rejected-item disposition; its source hash is optional metadata, not a gate.

The designer must return runtime-owned `<execution-output-root>/workflow-design/reference-manifest.json`, `static-contract-review.json`, and `semantic-probe-report.json` with schema versions `workflow-designer.reference-manifest.v1`, `workflow-designer.static-contract-review.v1`, and `workflow-designer.semantic-probe-report.v1`. Keep descriptors with path, schemaVersion, verdict, and exact runtime version; `sha256` may be recorded only as optional generated metadata and is not required or compared as a freshness/validity gate. A required semantic probe that is failed or unknown prevents readiness; compile success alone is not semantic evidence. Loom Skill Orchestrator governance wrappers must hand off to the owning domain orchestrator instead of copying its business steps.

## Target Autopilot AskUser Review

Every skill being enhanced must carry the conditional autopilot AskUser policy in its `SKILL.md`; local agent ask callers and workflow `AskUser` caller-facing hints must follow it. Review the structured `autopilot_ask_policy` and `autopilot_ask_surfaces` results before and after repair, including an explicit no-applicable-callers reason when appropriate. The coordinated repair returns `post_fix_review_sources_file`, an external JSON manifest of target-root-relative sources; the workflow governance reviewer returns `surfaceEvidenceFile`, an external JSON report with complete caller evidence and missing details. Independent validators and the trusted aggregator inspect those files and the actual current repaired sources, not the pre-repair shared snapshot. Workflow expressions use paths and scalar summaries instead of unbounded lists; retain complete legacy repair arrays for existing non-expression consumers. When genuine human approval is required, leave the active session pending instead of submitting an agent-generated approval. Exact evidence comparisons and the aggregate attestations are trust-boundary checks, not runtime-independent proof or approval.
