# Loom Skill Orchestrator Skill Local Reference (Offline)

This document holds the detailed rule set referenced by `/loom-skill-enhancement/SKILL.md`.

## Workflow Designer Subagent

Use this exact local workflow-design subagent whenever `/loom-skill-enhancement` needs to create or revise workflow JSON:

- [../assets/agents/loom-skill-enhancement-workflow-designer.agent.md](../assets/agents/loom-skill-enhancement-workflow-designer.agent.md)

Pass relative links to the target `SKILL.md`, workflow template, package lock, guide file, package-index file, audit artifacts, and any blocked seam evidence so the subagent can run independently from repository-global docs.

That declared `.agent.md` file remains the only authoritative behavior contract for the subagent. Do not require a mirror into `.github/agents/`, user-profile agent roots, or other discoverable agent folders. If the runtime supports direct exact-name resolution, invoke that exact subagent name while keeping the declared `.agent.md` file as the contract. If exact-name resolution is unavailable at runtime, resolve the same declared path from the current repository/workspace copy first and the corresponding global installed-skill copy second before failing, then pass the resolved file path plus the full file content into the subagent-driving call. Do not replace this route with a freeform approximate role or repository-global substitute prompt.

The subagent must generate node-level granularity where each node owns one visible responsibility and every SO weave-out path has a detailed blocked-action hint, including file/path context when relevant.

If the enhancement flow introduces a local `.agent.md` file for a reusable weave-out, that file must also be linked by relative path from the target `SKILL.md` and from the workflow template JSON weave-out hints or equivalent `skill_hint` guidance.

That local `.agent.md` file is also the authority source for the skill being enhanced subagent. Resolve the repository/workspace copy of the skill being enhanced first and the corresponding global installed-skill copy second before failing. Do not swap it for an ad hoc near-match role, repository-global prose, or a freeform summary during summary, review, or runtime invocation.

Current reusable local weave-out subagents owned by `/loom-skill-enhancement` are:

- [../assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md](../assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md)
- [../assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md](../assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md)
- [../assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md](../assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md)
- [../assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md](../assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md)
- [../assets/agents/loom-skill-enhancement-review-fix-loop.agent.md](../assets/agents/loom-skill-enhancement-review-fix-loop.agent.md)
- [../assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md](../assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md)
- [../assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md](../assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md)
- [../assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md](../assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md)
- [../assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md](../assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md)

When one of these subagents already matches the weave-out goal, prefer it over creating a new generic review node.

## Workflow Designer Reference Pack And Evidence

Before dispatching the local SO workflow designer, create one bounded reference manifest. It must point to the fresh guide JSON and the actual returned guide file, the same exact-runtime `workflow.schema.json`, `workflow.demo.json`, and successful demo compile audit, the target `SKILL.md`, applicable `AGENTS.md`, current requirements, current workflow source, current package lock, and the latest compile feedback when this is a revision.

Each entry records a normalized path, exact runtime version, `authorityRole`, read status, and validation result. `sha256` may be recorded only as optional generated metadata; while consuming development-support entries, do not require, calculate, compare, re-attest, freshness-check, or gate on it. Use these roles: `authority` for exact-runtime guide/schema/demo/demo-audit and version-matched runtime contract docs; `current_contract` for the current target contract, requirements, applicable rules, and workflow source; `diagnostic_evidence` for compile feedback and prior probe reports; `previous_runnable_reference` for an older runnable workflow only; and `supplemental` for generated C# shape files, small fixtures, and source excerpts. The schema, demo, and demo audit must share one generation-set identity as grouping metadata; hashes are not freshness proofs.

The exact-runtime guide/schema/demo/demo-audit set is authoritative. Current requirements and target contracts define business scope. An old runnable workflow is a comparison reference, never a schema authority or copy template. If it is supplied, record `previousRunnableReferenceDisposition` with source version, source path, copy time, reusable shapes, differences from the current schema and requirements, and rejected or deprecated items. Its source hash may be recorded only as optional metadata and is not required or compared as a freshness gate.

The designer writes three runtime-owned records under `<execution-output-root>/workflow-design/`: `reference-manifest.json` (`workflow-designer.reference-manifest.v1`), `static-contract-review.json` (`workflow-designer.static-contract-review.v1`), and `semantic-probe-report.json` (`workflow-designer.semantic-probe-report.v1`). Return descriptors containing normalized path, schemaVersion, verdict, and exact runtime version; `sha256` is optional generated metadata and is not a consumer freshness or validity gate. Do not write these records into the skill bundle or treat them as a second workflow state.

### Version-Matched Abstractions And C# Builder

The selected published SO package is the authority for its workflow/task contracts and current C# builder route. After a successful direct `loom --guide`, require and validate the absolute `contract_docs_root`, `contract_index_path`, and `builder_template_path` returned by that same apphost. They must be readable, remain inside the package's contract-docs root, and match the exact runtime version. Record the index, template, and every selected `.cs.md` reference page as `authority` entries in `referencePackManifest`. If the locked apphost does not expose these paths, stop with a runtime-version compatibility blocker; do not substitute repository source or a skill-local copy.

Read `index.md` first and follow its relative links only within `contract_docs_root`. For C# bindings, use version-matched `.cs.md` pages and `workflow-instance-builder.csx.md` as fenced, non-executable source references; never execute Markdown fences directly. Lua bindings require the exact package's Lua template and source references, emitted by its guide after R03. Runtime packages contain Markdown references rather than standalone source samples. The compiled runtime owns the exporter, engine adapter, and restricted host.

Use builder source as the only model-authored workflow representation. New workflows use `Build(WorkflowScriptInput input)`; revisions use `Edit(WorkflowInstance workflow, WorkflowScriptInput input)`. C# remains the default source for existing .NET bindings. Lua is allowed only when the root runtime and expression bindings select the verified shared Lua engine. The apphost—not the script—reads external workflow JSON and writes the canonical candidate. Never embed complete JSON or perform file I/O in a script.

For a new workflow or a revision, keep all inputs and outputs in an external run directory and use the same unified `loom` apphost/version through the `loom skill` route:

```text
loom skill --workflow-script --mode build --script-file <external-build.csx> --input-file <workflow-script-input.json> --output-file <external-workflow.json>
loom skill --workflow-script --mode export --input-file <draft-workflow.json> --output-file <external-edit.csx>
loom skill --workflow-script --mode edit --base-workflow-file <draft-workflow.json> --script-file <external-edit.csx> --input-file <workflow-script-input.json> --output-file <external-workflow.json>
loom skill compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>
```

`--mode export` emits an `Edit` starter from an eligible draft or unstarted workflow; it does not embed the input JSON. `--mode edit` reads/deserializes the external `--base-workflow-file` before invoking `Edit`. Accept the apphost-generated JSON only after same-apphost compile succeeds. Keep the existing SO lifecycle and workflow governance unchanged.
## Layered Design Evidence Protocol

Use the same ordered validation layers for every workflow-design dispatch: `runtime`, `JSON`, `graph`, `enum`, `expression`, `projection`, `dataflow`, `gate`, `ownership`, and `semantic`. Stop at the first failed or required-unknown layer; after repair, rerun all earlier layers before continuing. Compile is a validation checkpoint after the static layers, not proof of semantic readiness.

Return three runtime-owned JSON records under `<execution-output-root>/workflow-design/`:

- `reference-manifest.json` with schemaVersion `workflow-designer.reference-manifest.v1` and one entry per bounded input. Each entry records normalized path, exact runtime version, `authorityRole`, read status, and validation result; `sha256` may be recorded only as optional generated metadata and must not be required, compared, re-attested, freshness-checked, or gated on during consumption. The exact-runtime guide/schema/demo/demo-audit set shares one generation-set identity for grouping only.
- `static-contract-review.json` with schemaVersion `workflow-designer.static-contract-review.v1`. It records each layer result, schema coverage, expression audit, projection matrix, gate-producer-route matrix, ownership review, plain-language review, and gate failure-guidance review.
- `semantic-probe-report.json` with schemaVersion `workflow-designer.semantic-probe-report.v1`. It records stable `probeId` values, same-runtime fixture and command evidence, expected/observed paths and types, artifact and source/copy/case/run identity evidence, and the verdict.

A required probe is any semantic behavior used by the candidate that involves an external or canonical projection, an emitter, a gate-consumed family, or source/copy/case/run identity. A required `failed` or `unknown` probe blocks readiness. Optional behavior not used by the candidate may remain `unknown`, but it cannot support a readiness claim. A previous workflow is `previous_runnable_reference` only and must have a source/version/hash/copy-time disposition with reusable shapes, current differences, and rejected items.

## Workflow File Language

Workflow definition files are the canonical English information carrier across AO, SO, and skills being enhanced under Loom Skill Orchestrator governance. Keep workflow-owned schema keys, node and transition names/descriptions, workflow phases, expressions, hints, failure guidance, evidence references, and control metadata in English. Keep user/business payload values and localized user-facing output in their source or requested language; localization belongs in the presentation layer and must not change workflow keys or control semantics.


## Caller File Preparation Contract

The calling agent must create the full input set on disk before one `loom skill` CLI call and pass only paths. Prepare every required script, JSON, workflow, reference, patch, context, and result input in one step. The CLI preflights all required files before reading or writing. Inline script, JSON, and replacement content is not a supported input form.
## Workflow Identity

For `templateKind: so-governed-target-skill`, require root `taskType`, `workflowKind`, `caseId`, and `runId`. Valid enhancement pairs are `skill_enhancement` with `so_self_bootstrap` or `target_skill_enhancement`; business workflows for the skill being enhanced use a target-specific task type with `target_skill_business`. A `template:` run marker is replaced with a generated `run-<guid>` on fresh materialization or the first new run, and the resulting runId remains stable through compile, run, resume, audit, and completion evidence.
## External Result Projection And Gate Evidence

External `SubagentCall`, `AskUser`, and `WaitResume` transitions use one explicit dataflow contract:

- validate `requiredInputs` as payload-relative paths or already-present context inputs;
- extract `resumeOutputKey` relative to the resume payload;
- write the extracted value to `outputPath`;
- apply explicit `outputBindings` for every additional output family.

Governed templates must not rely on an implicit payload wrapper. Use `payload.result` with `resumeOutputKey: result` and a context `outputPath` for canonical projection. `satisfiesGateIds` and `publishesOutputFamilies` are declarations only; a required family must have a concrete producer through `outputPath` or an explicit binding. Gate contracts may declare `valueSemantics` (`present`, `nonEmptyString`, `nonEmptyArray`, `nonEmptyObject`, or `booleanTrue`) and `instanceBinding: current_workflow_instance`.

Every compile, run, and resume audit step may emit `workflow.dataflow.json` next to Mermaid, HTML, the workflow backup, and `workflow.analysis.json`. This report is the machine-readable source for transition payload paths, projections, produced context paths, published families, gate mappings, route names, and unresolved producer issues.

A failed workflow instance can recover to its previous state and resume when the request identifies the most recent failed transition belonging to that state. Missing failure history, previous-state, or transition-ownership evidence must fail closed. The runtime restores it to `Running`, retries from that state, and preserves the failed history, event log, and audit evidence. A succeeded workflow instance remains terminal for resume and requires a fresh external workflow copy.

## Enhancement Scope

- Enhancement business outcome is skill-being-enhanced creation or modification; runtime-only checks are supporting evidence, never the final deliverable.
- Bind the exact published version from the checked-in lock and current version block. For supported beta CLI/MCP and new beta `rust-so` workflows, prefer `Techne.Loom.Runtime.Rust.<rid>`; use the same-version `Techne.Loom.Runtime.<rid>` package only after authoritative Rust-package absence is confirmed. Derive the channel from the locked version. C#/legacy workflows remain bound to their recorded .NET runtime.
- The host agent detects the current OS, architecture, and Linux libc and selects exactly one supported RID. Already-available shell/runtime capabilities may perform local checks and safe extraction; network acquisition must follow the ordered L0-L6 policy below, and shell availability alone does not authorize a network request. Do not add a fixed bootstrap script, require an installed `dotnet` host, or create a resolver-owned descriptor.
- Before extraction, verify exact package ID/version/RID, nuspec, fixed `runtime.json` manifest, archive size, duplicate entries, safe paths, apphost, and English guide tree. NuGet.org package bytes must match only the exact registration `catalogEntry.packageHash`; a separate NuGet `.nupkg.sha512` sidecar is not required. The exact same-version GitHub Release fallback must use the `.nupkg.sha512` link in the selected package index and match it to GitHub package bytes. Keep checksum authorities source-specific; retrieving the fallback through `gh` CLI remains L6. Fail closed when a required check cannot be performed.
- Prefer a fully validated immutable generation from the shared current-user OS-temp Loom runtime cache when exact package ID/version/RID and full `.nupkg` SHA-512 match; only then check the standard NuGet global-packages cache. On a complete miss, acquire only the exact locked package through the L0-L6 policy in `reference/execution-contract.md`; for NuGet, verify only against exact registration `catalogEntry.packageHash` (no separate NuGet sidecar); for GitHub fallback, verify the exact `.nupkg.sha512` link in the selected package index. Keep checksum authorities separate; safe extraction and apphost/guide checks remain mandatory.
- Directly run `loom.exe --guide` on Windows or `loom --guide` on Unix immediately after extraction. Validate the returned version, absolute `docs_root` and `guide_path`, path containment, and readability before planning or workflow work.
- MCP is optional and is not a package-startup or guide gate. Do not perform a required pre-guide fragment inspection. A later workflow step may use local MCP when useful; its launch binding comes from the running apphost identity and a dispatched MCP application error is not silently retried.

## Dependency Acquisition Fallback Policy

For external runtime, dependency, and artifact acquisition, use the first available integrity-checked tier. For the SO runtime, L0 checks the validated shared cache before the standard NuGet cache.

- **L0:** Existing local artifacts and caches, after exact identity/version/RID and integrity checks.
- **L1:** An available Agent/Host-controlled fetch for the exact NuGet package, without a downloader subprocess.
- **L2:** Only an already-installed executable `nuget.exe`, and only for the exact NuGet package.
- **L3:** A native in-process HTTP API in an already-installed language runtime, such as Node `fetch`, Python `urllib`, or .NET `HttpClient`; A direct in-process .NET `HttpClient` call from PowerShell is L3; PowerShell `Invoke-WebRequest`/`Invoke-RestMethod` remain L6. Do not spawn a downloader or install a runtime.
- **L4:** Only an explicitly configured exact GitHub Release MCP asset with the approved repository, tag, asset name, and matching `.sha512` sidecar.
- **L5:** Another already-available and independently approved Host/MCP artifact source with exact artifact identity and required integrity evidence.
- **L6:** Any general-purpose network CLI only after L0-L5 are exhausted and after explicit user approval for this single operation. PowerShell `Invoke-WebRequest`/`Invoke-RestMethod`, `curl`, `gh`, `wget`, BITS, and equivalent shell/network download CLIs are L6; `nuget.exe` is the sole earlier CLI exception. A direct in-process .NET `HttpClient` call from PowerShell is L3; PowerShell `Invoke-WebRequest`/`Invoke-RestMethod` remain L6. Approval names the exact tool, source/host, artifact and version, destination, and purpose.

After any failed request, do not automatically switch transports to repeat the same artifact/source. A nonblocked source may be retried only as an explicit L6 operation after L0-L5 are exhausted and the user approves that exact CLI action. If the source or request is explicitly blocked or denied by network/security policy, stop all attempts to that source through every transport; continue only with an independently configured and approved fallback source, otherwise stop and report the blocker. If the user denies CLI approval, stop and do not switch tools or sources to evade that decision. Never install a runtime or downloader solely for acquisition. These instructions do not override OS, endpoint, proxy, network, or EDR/SOC controls and cannot guarantee alerts will stop. Preserve exact package ID/version/RID and source-specific hash authority (NuGet exact registration `catalogEntry.packageHash`, with no separate sidecar; GitHub exact selected-index `.nupkg.sha512` link), plus safe archive checks, extraction, apphost, guide, and cache identity.

Every SO-routed skill, including each skill created or updated by `/loom-skill-enhancement`, also follows the Exact NuGet Acquisition Completion Rule in `reference/execution-contract.md`: downloading a missing exact-version NuGet package is allowed and required, and a local miss never ends the run or permits a version, RID, channel, or local-build substitute. When L0-L2 miss, write and run a run-scoped single-purpose download program outside source and skill folders on an already-installed runtime's in-process HTTP API (.NET `HttpClient` hosted by PowerShell or `dotnet`, Python `urllib.request`, or Node `fetch`); never call `curl`, `wget`, `gh`, BITS, `Invoke-WebRequest`, or `Invoke-RestMethod` while such a runtime exists, not even as an L6 retry. Retry by re-running the same program, and use an approved L6 CLI only when no installed runtime offers an in-process HTTP API. After a nonblocked failure, also use every independently configured same-version fallback source. The run never completes, skips, or terminates without the verified exact package: a policy block or denial, a denied L6 approval, an exact version not yet published on any approved source, or repeated integrity mismatch is never bypassed and only places the run in a resumable acquisition-pending pause that asks the user for an approved way forward.

Validate the exact RID package and fail closed on any mismatch:

1. Read `resolved_version` from the checked-in lock and derive its channel. Never use a floating version or latest alias.
2. Detect one supported RID from the host. Reject an unsupported or ambiguous OS/architecture/libc result.
3. Reuse a fully validated shared current-user runtime cache entry first, then the standard NuGet global-packages cache. On a complete miss, acquire only the exact locked package through the ordered L0-L6 policy in `reference/execution-contract.md`. For NuGet, verify only against exact registration `catalogEntry.packageHash`; do not require a NuGet sidecar. For GitHub fallback, verify the exact `.nupkg.sha512` link in the selected package index against GitHub package bytes, without mixing checksum authorities. Never float to latest.
4. Open the `.nupkg` as ZIP content. Reject traversal, absolute/non-canonical paths, duplicates, oversized entries, unexpected payloads, and a mismatched root nuspec.
5. Require `tools/<rid>/runtime.json`, the unified apphost (`loom.exe` on Windows or `loom` on Unix), and `tools/<rid>/docs/en/guides/loom-guide.md`. Verify product, exact version, RID, entrypoint, docs root, and guide path against the manifest.
6. Extract only after the archive passes validation. Keep the runtime directory outside the skill bundle; set executable permission on Unix as needed.
7. Directly run the extracted apphost with `--guide`. Read successful stdout JSON only; verify exact version, absolute guide/docs paths, containment and file readability. Failed stderr is not guide evidence.

## Extracted Package Guide Entry

This skill publishes no `so-guide*.md` file. The authoritative guide is the English documentation tree carried by the exact RID package.

1. Read the locked version and derive its package channel.
2. Acquire and validate one package matching the already bound workflow runtime (`Techne.Loom.Runtime.Rust.<rid>` for a new beta `rust-so` workflow, or the exact .NET package for `dotnet-so`), then safely extract it. Do not switch implementation after workflow creation.
3. Run `loom.exe --guide` from the extracted package on Windows or `loom --guide` on Unix. No DLL, `.deps.json`, `.runtimeconfig.json`, or .NET CLI invocation is part of the runtime contract.
4. Parse the JSON result and validate the exact version, absolute `docs_root` and `guide_path`, containment, and readability. Treat the returned `guide_path` as the version-specific authority; do not construct it from the installed skill path.
5. Continue compile/run/resume with that same extracted apphost and one external workflow copy.

## Runtime Documentation Path Resolution

Resolve every additional English runtime page only beneath the exact `docs_root` returned by the selected apphost's successful `--guide` JSON. Verify version match, containment, and readability, then pass the resolved paths through `referencePackManifest` or the bounded parent reference context. Never resolve package docs relative to the installed skill, and never require package documentation to be copied into or bundled with a skill. Any existing target-local copies are optional supplements only; translated pages are localization aids.

## Re-Enhancement Upgrade Gate

When the skill being enhanced already shows Loom Skill Orchestrator governance signals:

- use the exact version in `so-package-lock.json` and derive the channel from it
- reacquire and validate the matching self-contained RID package before new enhancement work
- run its apphost `--guide`, parse the result, and read `guide_path` before editing
- compare the current skill and workflow assets against that fresh guide

## Verified Audit-Step Reuse

The unified apphost route `loom.exe skill copy-audit-step` on Windows or `loom skill copy-audit-step` on Unix copies only a previously verified audit step. It writes `audit-reuse.json` with source paths/hashes, verifier, reason, `artifact_origin: verified-copy`, and `official_execution_evidence: false`.

The source must contain `workflow.mermaid.md`, `workflow.html`, and `workflow.json`; optional analysis/dataflow/summary files are copied when present. Source and destination hashes are verified and destination collisions fail. Reuse preserves audit presentation only; it never replaces official direct-apphost `run`/`resume`, event logs, gate evaluation, package validation, or guide evidence.

## Re-Enhancement Template Strategy

Every re-enhancement pass records whether the template change is `local_patch`, `structural_refactor`, or `full_regeneration`. Use the old template as a comparison input only; current requirements, governance rules, and the fresh direct-apphost guide control the new candidate.

Optional MCP support for later workflow operations lives in `../assets/agents/loom-skill-enhancement-mcp-startup.agent.md`; it cannot acquire the runtime, capture the guide, or gate startup.

## Workflow Template Governance Baseline

- Plan before editing the skill being enhanced; analyze inputs, outputs, routes, ownership, gates, and expected evidence.
- Keep workflow JSON canonical; regenerate Mermaid and audit views after template changes.
- Start from one fresh external workflow copy and preserve its case/run identity through compile, run, resume, and audit.
- Use `loom.exe skill`/`loom skill` for compile, run, resume, inspection, and audit commands. Compile is validation only; full-delivery governed completion requires run/resume to final `Done`.
- Boundary checks, owner-specific approvals, route coverage, business-output gates, and strongest-earned blocked outputs remain required. Removing the startup MCP gate does not weaken those business checks.
- Use `/loom-ask-user` as the default agent-facing structured question tool, whether or not a workflow exists. It is an independent peer of the optional workflow `AskUser` node; neither depends on the other. The workflow node requests only its declared user-owned choices. Runtime-owned package facts, host paths, guide results, and provenance use runtime-owned continuation.
- Direct edits to a running workflow remain blocked-state-only emergency workarounds approved by the user; immediately return to direct apphost compile/run/resume.

## Governed Validation Enforcement

- Direct `loom.exe skill compile`/`loom skill compile` and workflow-load paths reject governed templates that omit the root validation contract.
- Compile/load rejects `AskUser` seams that request reserved runtime-owned fields such as workflow paths, event logs, audit paths, or system-generated provenance.
- Terminal routes must satisfy their declared business-output gates; blocked routes must publish the strongest-earned business outputs before a runtime-owned wait.

## Self-Contained Apphost Preflight

Before any governed work, verify the locked product+RID package identity and hash, archive safety, manifest, apphost and guide assets; extract safely; then run and validate a fresh `--guide` result. No package bundle assembly, descriptor file, DLL startup contract, or mandatory MCP registration/fragment-inspection step is required.
## Boundary Check And Approval Gate (Compulsory)

This gate applies with equal force to `/loom-skill-enhancement` self-bootstrap runs **and** to every skill being enhanced under Loom Skill Orchestrator governance. Both the SO skill's own execution and the skills being enhanced are forced onto the route under Loom Skill Orchestrator governance: no next step may proceed until it has passed a boundary check on the exact external runtime workflow copy; steps that cross owners additionally require explicit approval or structured continuation for that specific next step.

- A **boundary check** is the machine-readable validation of every transition before advancing. It must confirm `guardExpression` eligibility from declared evidence (never claiming execution output already exists), and when leaving the current state it must satisfy gate predicates (`passExpression`) over runtime evidence, plus route coverage, seam ownership, strongest-earned blocked outputs, or terminal business-output gates.
- Internal deterministic transitions — `stateUpdate`, `conditionBranch`, `memoryRead`, and native-code/tool steps whose guard/pass predicates are machine-evaluable — are validated by the boundary check itself; they do not require a separate user approval. Owner-crossing seams DO require explicit continuation: (a) an explicit approval/instruction from the user at `AskUser` seams for declared user-owned fields or decisions, or (b) a structured non-human continuation payload whose literal `skill_hint` plus blocked step kind point to a machine-continuable seam such as `WaitResume`.
- No next step may advance on inferred intent, prose alone, a stale guide result, compile success, an unapproved draft copy, local orchestration, or direct workflow JSON edits — and no transition may claim execution output already exists before its predicates have evaluated.
- If the boundary check fails closed — missing predicates, ownership violations, governance-only evidence, an unapproved route, or a seam without explicit continuation — stop and keep that failed state. Do not fabricate success proof, switch workflow copies mid-chain, claim governed completion from a blocked payload, or substitute local execution.
- Compile-clean is only a boundary-check precondition, never approval to skip further gates. Both self-bootstrap runs and governed enhancement of the skill being enhanced slices must apply this gate at every transition on the same external runtime copy until final `Done`.

## Shared Context And Parallel Enhancement Batches

Build one bounded `shared_review_context` after exact package validation and a fresh direct-apphost guide result. Include real checked-in snapshots, a source manifest, guide/schema/runtime references, package evidence, and the same external workflow-copy identity. A `context_hash` may be recorded only as optional generated metadata; consumers do not require, calculate, compare, re-attest, freshness-check, or gate on it. Independent external subagents consume the context by reference.

Model independent review or validation transitions in one `whenAllPass` group with one shared target state. The SO runtime must persist every expected external wait and join only after all results return. Aggregate every finding before one coordinated repair. After repair, run a second complete parallel validation batch, aggregate it, and finish with one serial validation transition for JSON, graph/dataflow, compile, schema/demo, and ordered runtime checks. Partial or duplicate batches fail closed. This policy belongs to enhancement governance and does not add a generic runtime Review engine.

## Governance and Official Run Surface

In exclusive Loom Skill Orchestrator governance mode:

- Loom Skill Orchestrator is the only official execution authority.
- Official skill runs are only:
  - `loom.exe skill run` on Windows
  - `loom skill run` on Unix
- Official workflow operations for `/loom-skill-enhancement` and any skill being enhanced under Loom Skill Orchestrator governance must be executed from published SO package artifacts for the bound version and derived channel unless a blocked-state emergency exception was explicitly approved.
- Gate predicates must bind declared required output fields explicitly — non-empty values, success/passed state, belonging to the current workflow instance — not a single aggregate flag such as `gate_outputs_present == true`.
- Official runnable route guards after review-fix must require both `review_fix_loop_evidence != null` AND `commit_report_ready.status == 'ready'`, with explicit blocked/needs-validation stop or wait paths when readiness is not proven.
- Terminal business-output gates before final `Done` must include a boundary-check/approval-gate trail covering every transition on the same external runtime copy and concrete target-deliverable-change evidence (`completion_by_target_skill_changes` or file/diff evidence). Checked-in asset path existence alone cannot satisfy a business-output gate.
- Enhanced target `SKILL.md` files must say that ordinary workflow changes stay on the SO CLI path and that direct workflow JSON edits are blocked-state-only, user-approved emergency workarounds.
- Enhanced target `SKILL.md` files must also say that Windows PowerShell 5.1 package-channel restores use ZIP-based `.nupkg` extraction, that HTTP probes add `-UseBasicParsing` when those PowerShell web cmdlets are used, and that failed extraction or guide commands cannot be recorded as success proof.
- MCP is optional after the fresh guide step. Use a local MCP server only when a later operation benefits from it; bind it to the current apphost identity. Do not make MCP registration or fragment inspection a startup or guide gate. Web and remote transports remain unsupported.

## Think-Out-Loud Required Fields

Report runtime package fields once prepared, after every SO apphost execution, and on each progress update:

- `resolved_runtime_version`
- `runtime_package_id`
- `runtime_rid`
- `runtime_package_sha512`
- `runtime_preflight_result`
- `runtime_extraction_directory`
- `runtime_apphost_path`

Report audit fields after every SO binary execution and on each progress update:

- `mermaid_file`
- `html_file`
- `analysis_file`
- `dataflow_file`
- `must_show_to_user_files`
- `workflow_location_summary`
- `execution_confidence`
- `estimated_overall_progress`

Every Skill-route apphost execution (`loom.exe skill` on Windows or `loom skill` on Unix) must begin its think-out-loud update with the current verified Mermaid, HTML, Analysis, and Dataflow artifacts in that order. Each artifact is a Markdown link immediately followed by a `text` fence containing the same complete absolute verified runtime address, normalized with `/`. Do not substitute a workspace-relative address or shorten the path. After the four link-and-fence pairs, print localized headings in this order: `## 执行信心: x%`, one short reason, `## 预计整体进度: x%`, and one brief progress sentence. For English interaction, use `## Execution confidence: x%` and `## Estimated overall progress: x%`. Confidence estimates the likelihood that the requested work will be completed successfully; estimated overall progress describes approximate completion of the whole request. Use only paths verified by the current call or the latest verified continuity set. For `not_emitted`, say that the render is unchanged; for `runtime_path_only`, preserve verified paths as technical evidence; for `delivery_failed`, report the failure and next action without a guessed link. Use complete absolute addresses in the report; workspace-relative mirrors are only separate host/editor open actions.

All progress, blocked, error, and completion prose must use the current interaction language and plain words. Do not use workflow-only labels such as `FPx`, `xxx_preflight_xxx`, node IDs, gate IDs, or internal field names as the user-facing explanation. Keep exact identifiers in a separate technical-details or evidence section.

`must_show_to_user_files` should contain the same ordered file list for the current SO binary execution. This list is an audit list, not a link guarantee. A host card or notification can supplement the fixed link-and-fence block but cannot replace it.

## Plain-Language Feedback For Every Language

Write every user-facing progress, blocked, error, and completion update in the user's requested language for a high-school reader with no workflow background. English is not automatically plain language. Use short sentences and everyday words; state what happened, whether the user's work or data is still safe, why it happened, and the next action, in that order. Translate internal status values, step kinds, node IDs, gate names, handoff terms, runtime details, and audit jargon before exposing exact technical details. Keep commands, paths, IDs, and evidence fields in a separate technical-details section only when needed. When creating or updating a skill being enhanced, copy this rule into its `SKILL.md`, user-facing subagent prompts, failure guidance, and workflow hints.

## Delivery Completion Gate

- Completion requires requested deliverables of the skill being enhanced to exist and governance wording to be aligned.
- Runtime validation artifacts alone cannot serve as sole completion evidence.
- Failed stderr output from the direct apphost `--guide` operation cannot be saved as guide evidence.
- For templates for the skill being enhanced with root `templateKind: so-governed-target-skill`, completion also requires the governed validation contract, route-aware business-output gates, and seam ownership declarations to be present and compile-clean.
- Completion evidence for skills being enhanced should cite the final workflow template, compiled Mermaid, workflow analysis report, confirmation-loop result, node-to-file or node-to-artifact map, and the boundary-check/approval-gate trail covering every governed transition on the same external runtime copy.
- Terminal completion must also include target-deliverable-change evidence (`completion_by_target_skill_changes` or file/diff evidence showing the requested checked-in deliverables were created or modified), not just their path existence.
- Completion evidence should also distinguish three categories explicitly when they differ: checked-in source deliverables, runtime-owned temporary artifacts, and runtime-owned completion manifests that reference checked-in source deliverables.
- Post-run workaround reporting should include decision trigger, alternatives considered, risk justification, rollback plan, and follow-up acknowledgement request. The default acknowledgement reminder is non-blocking unless the user explicitly requests blocking behavior.
