# Execution Contract

Read this file before runtime acquisition, workflow authoring, compile, run, resume, or version migration. It contains the detailed payload and execution rules intentionally omitted from the compact skill entry.

## Workflow File Language

For runtime behavior, CLI, schema, and workflow-control semantics, use the exact selected apphost's fresh English guide, same-apphost schema/demo and successful compile, and version-matched English docs as authority. Translated public docs are localization checks only and cannot override that evidence. Workflow definition files are canonical English carriers for workflow-owned schema keys, node and transition names/descriptions, phases, expressions, hints, failure guidance, evidence references, and control metadata. Keep user/business payload values and localized presentation in their source or requested language without changing control semantics.

User-facing progress, blocked, error, and completion text must use plain words in the current interaction language. Never use workflow-only labels such as `FPx`, `xxx_preflight_xxx`, node IDs, gate IDs, or internal field names as the explanation; keep exact identifiers in technical details or evidence only.
## Caller File Preparation Contract

Before one CLI call, the caller must prepare the complete input set on disk and close every input file. Pass paths only for `--script-file`, `--input-file`, `--base-workflow-file`, `--verify-script`, `--reference-workflow-file`, `--patch-content-file`, `--patch-target`, `--workflow-file`, `--objective-file`, `--context-file`, `--instance-file`, and `--result-file`.

Do not pass script source, JSON, patch replacement text, or reference content inline. Do not ask the CLI or a later step to create a missing input or repair an earlier partial file. The CLI preflights all required input files before reading or writing. Destination files such as candidate, verification, and audit outputs may be created by the CLI.
## Continuation Planning

Before planning a continuation or resuming, read the [live-wait and recovery checklist](./planning-and-validation.md#continuation-planning-and-recovery); verify saved state after any failed command before choosing a correction.

## Workflow Identity

Every root `templateKind: so-governed-target-skill` workflow declares `taskType`, `workflowKind`, `caseId`, and `runId`. Use `skill_enhancement` with `so_self_bootstrap` for self-bootstrap or `target_skill_enhancement` for an outer enhancement run. Use a target-specific business task with `target_skill_business` for target business work. `caseId` remains the business-case link; a checked-in template may mark `runId` with `template:` and the first fresh materialization or `ReadyToStart` run replaces it with one generated `run-<guid>`. Compile, run, resume, audit, and completion evidence for that external copy must preserve the same runId.

## Workflow Contract

### Inputs

- root of the skill being enhanced path that directly contains `SKILL.md` and `assets/so-workflow/`
- deterministic skill goal or upgrade request
- requested changes to the skill being enhanced
- enhancement runtime version authority: the installed enhancer’s checked-in `assets/so-workflow/so-package-lock.json` plus the current CI/CD-managed skill package version block; derive channel from the bound version shape instead of asking the user
- Guide input: directly execute the extracted unified Loom RID apphost (`loom.exe` on Windows, `loom` on Unix) with top-level `--guide`; it returns JSON with `version`, `docs_root`, and `guide_path`
- optional JSON context file for `loom skill run`; each supplied declared, non-runtime-owned field replaces its existing value and is persisted to the same workflow instance for later resumes
- optional audit output root

### Self-Bootstrap Assets

- `assets/so-workflow/loom-skill-enhancement--so-template.json` and `contract.json` for existing `dotnet-so` sessions only
- `assets/so-workflow/loom-skill-enhancement--so-template.lua.json` and `contract.lua.json` for `rust-so` and all new sessions
- `assets/so-workflow/so-package-lock.json`
- `assets/agents/loom-skill-enhancement-mcp-startup.agent.md` (optional local MCP support for later operations; it is not part of package acquisition or guide capture)


### Defaults

- The planning artifact is a temporary, runtime-owned file for one enhancement run: write `plan/skill-plan.md` under the current `exec-<timestamp>-loom-skill-enhancement-result/` output root. Never copy, move, migrate, or include its content in the skill being enhanced's `assets/`, package, release, or deliverables. Runtime-owned context and completion evidence may retain its path; a hash may be recorded only as optional generated metadata and is never a consumer validity or freshness gate. Do not require or publish a checked-in `assets/so-workflow/skill-plan.md`.
- Keep stable Loom Skill Orchestrator-owned template, lock, reference, and agent materials under `assets/so-workflow/`; keep mutable plans and run checklists under the execution output root.
- Official workflow operations use only the exact published self-contained product+RID package bound by the skill version block and package lock. Keep repository builds as implementation/test evidence, not official skill execution.
- The host agent detects OS, architecture, and Linux libc and selects one supported RID. It first reuses a fully validated generation in the shared current-user OS-temp Loom runtime cache, keyed by exact package ID/version/RID/full `.nupkg` SHA-512; on a miss, it checks the standard NuGet cache, then acquires the exact locked package. No installed `dotnet` host, resolver, DLL mode, fixed bootstrap script, or cache lock is required.
- Treat `.nupkg` as ZIP content. Reject package identity/version/RID/hash/manifest mismatches, unsafe paths, and oversized archives before extraction. If the host lacks a required verification capability, report a concrete diagnostic and keep the run in a resumable acquisition-pending pause rather than lowering checks or asking which recovery mode to use. A missing acquisition capability moves to the next tier under the Exact NuGet Acquisition Completion Rule below; neither case ends the run without the verified exact package.
- Extract the apphost and documentation to a per-run external runtime directory. Run top-level `loom.exe --guide` on Windows or `loom --guide` on Unix, then use `loom.exe skill <command>` or `loom skill <command>` for Skill operations. A fresh readable `--guide` result is required before planning or workflow work. Continue compile/run/resume with that same apphost and exact external workflow copy.
- The host may use already available shell/runtime capabilities for local verification and safe extraction. Network acquisition must follow the ordered L0-L6 Dependency Acquisition Fallback Policy below; a shell or scripting host being available does not itself authorize a network request. Do not add a fixed checked-in runtime restore script or generate a resolver-owned launch descriptor.
- MCP is optional and is not a startup/guide gate. Use it only if a later step benefits from its tools; bind it to the current apphost identity. Do not require MCP registration or pre-guide fragment inspection.
- Treat the checked-in workflow template as immutable; every official run starts from a fresh external workflow copy and any resume continues against that same persisted copy.
- Keep compile and audit artifacts outside the skill folder unless the user explicitly chooses otherwise. Write JSON artifacts as indented multi-line JSON; keep compact JSON only for JSONL, MCP/CLI wire payloads, and explicit canonical hash projections.
- Verify every output path exists and is readable. The fixed AO/SO artifact report uses complete absolute paths; verified workspace-relative mirrors are only for separate editor-open actions. Git tracking is never a delivery condition.
- In exclusive Loom Skill Orchestrator governance mode, direct apphost `loom.exe skill run`/`resume` on Windows or `loom skill run`/`resume` on Unix are the official workflow execution surfaces.
- Direct edits to a running external workflow copy remain blocked-state-only, user-approved emergency workarounds; immediately return to direct apphost `compile`, `run`, or `resume`.
- If package identity, version, hash, manifest, archive, or bundled guide validation fails, discard that artifact and continue same-version acquisition/retry under the Exact NuGet Acquisition Completion Rule; if no approved source remains, preserve the run and pause resumably. If extraction, apphost startup, or `--guide` validation fails after package verification, preserve failed evidence and stop. Never turn stderr or a missing file into success proof.
- After every SO apphost audit-producing call, follow [Mermaid artifact delivery](mermaid-artifact-delivery.md): use actual artifact paths from the result, verify Mermaid/HTML/analysis/dataflow files, and do not guess missing paths.
- When unattended mode is explicitly declared in-session, use the existing reversible-workaround decision contract. Do not infer unattended mode from prior turns.

### Exact-Version Runtime Package Acquisition

- Treat `assets/so-workflow/so-package-lock.json` as the only version authority. Read `resolved_version` and derive the release channel from it; never ask the user to choose a channel or float to `latest`.
- Detect exactly one supported RID from the current host: OS, architecture, and Linux libc must all match. Stop with a concrete error when detection is unsupported or ambiguous.
- Resolve the current user's OS temporary directory through a host-native API. Share `<OS-temp>/TechneLoom/runtime-cache/` across Agent and Skill modules; never put cache state in a skill bundle or workspace, and never let it override the exact lock or detected RID.
- A generation contains the verified `.nupkg` and its validated apphost/docs extraction. Its identity is exact package ID, version, RID, and the full verified `.nupkg` SHA-512 in lowercase hex. A directory suffix may start with four hash characters, but extend it on any collision and always compare the full hash.
- Reuse a matching generation only after recomputing the `.nupkg` SHA-512 and rechecking package ID/version/RID, nuspec, `runtime.json`, archive size and safe paths, apphost, and English guide files. If absent, check the standard NuGet global-packages cache; on a complete miss, follow the Dependency Acquisition Fallback Policy below to acquire only the exact locked SO package. Do not bypass the policy by starting an unapproved downloader.
- For NuGet, compare downloaded `.nupkg` bytes only with `packageHash` from the exact locked version registration `catalogEntry`; do not require or fetch a separate NuGet `.nupkg.sha512` sidecar. For GitHub fallback, use the exact-version `.nupkg.sha512` link in the selected package index, verify that it resolves, and compare its value with the downloaded GitHub package bytes. Keep checksum authorities source-specific; fetching through `gh` CLI remains L6 and requires one-operation approval. Never use a floating version or latest alias.
- Stage and validate a new or repaired generation in a unique sibling directory, then publish it with an atomic same-volume rename. Never overwrite a different valid package or mutate files used by a running apphost. On a prefix collision, extend the prefix; do not replace the existing generation. Do not add a cache lock, fixed checked-in restore script, second resolver, or launch descriptor.
- Enforce archive and entry-size limits, duplicate/path-traversal checks, manifest identity, exact apphost path, and documentation presence before extraction. Extract into the external execution output root and set Unix execute permission where needed.
- Record exact package ID/version/RID, source, full SHA-512, manifest/archive validation, extraction path/result, and direct apphost path as runtime-owned evidence.
- Run `loom.exe --guide` on Windows or `loom --guide` on Unix immediately after extraction. Validate the returned exact version, absolute docs/guide paths, containment, and readability before any downstream work.

#### Dependency Acquisition Fallback Policy

For an external runtime, dependency, or artifact, use the first available integrity-checked tier below. This policy does not grant network access or govern routine source-control operations or normal CI/repository restores. A missing capability may be skipped.

- **L0 — existing local artifact/cache.** Reuse a known workspace artifact, shared current-user runtime cache, standard NuGet package cache, or configured local dependency only after confirming exact artifact identity, version/RID where applicable, and required integrity. For SO runtime packages, check the validated shared cache before the standard NuGet global-packages cache.
- **L1 — Agent/Host-controlled fetch.** Use an available controlled host fetch for the exact NuGet package without starting a downloader subprocess. If unavailable, skip this tier.
- **L2 — existing NuGet client.** Use only an already-installed, executable `nuget.exe`, and only for the exact NuGet package. Do not install `nuget.exe`, .NET Framework, a .NET SDK, or another runtime for acquisition.
- **L3 — existing runtime HTTP API.** Use an already-installed language runtime native in-process HTTP API, such as Node `fetch` or Node `fetch`. A direct in-process .NET `HttpClient` call from PowerShell is L3; PowerShell `Invoke-WebRequest`/`Invoke-RestMethod` remain L6. Do not spawn a downloader or install a runtime. Deliver this tier as a run-scoped download program file, as defined by the Exact NuGet Acquisition Completion Rule below.
- **L4 — exact configured GitHub MCP release asset.** Use only an already-configured approved repository, exact release tag and asset name, and matching `.sha512` sidecar. Do not search for a similar binary.
- **L5 — other approved Host/MCP artifact source.** Use only an already-available source independently configured and approved for the exact source and artifact, with its required integrity evidence.
- **L6 — general-purpose network CLI; explicit approval required.** Only after L0-L5 are exhausted, obtain user approval for this single operation. PowerShell `Invoke-WebRequest`/`Invoke-RestMethod`, `curl`, `gh`, `wget`, BITS, and all other first- or third-party shell/network CLIs are L6; `nuget.exe` is the sole earlier CLI exception. A direct in-process .NET `HttpClient` call from PowerShell is L3; its web cmdlets are L6. Approval must name the exact tool, source/host, artifact and version, destination, and purpose; it is not reusable for another operation. If approved PowerShell 5.1 web cmdlets are used, add `-UseBasicParsing`; this does not change the L6 approval requirement.

After any failed request, do not automatically switch transports to repeat the same artifact/source. A nonblocked source may be retried only as an explicit L6 operation after L0-L5 are exhausted and the user approves that exact CLI action. If the source or request is explicitly blocked or denied by network/security policy, stop all attempts to that source through every transport; continue only with an independently configured and approved fallback source, otherwise stop and report the blocker. If the user denies CLI approval, stop and do not switch tools or sources to evade that decision. Never install a runtime or downloader solely to acquire a dependency. These instructions do not replace or override operating-system, endpoint, proxy, network, or EDR/SOC controls and cannot guarantee that security alerts will stop. A security block is a stop condition, not permission to probe another transport.

#### Exact NuGet Acquisition Completion Rule

Downloading a missing exact-version NuGet package is allowed and required for this skill and for every skill it creates or updates.

- **A local miss is never terminal.** A missing, unreadable, or failed-verification exact SO runtime package or other exact-version NuGet package triggers acquisition. Do not end the enhancement, skip the step, mark it complete, or substitute another version, RID, channel, local/test build, or agent-native execution because the package is absent.
- **Runtime program first.** When L0-L2 do not yield the verified package, write a short single-purpose download program file under `<execution-output-root>` or the OS-temp staging directory, never in source or skill folders, that uses an already-installed runtime's in-process HTTP API: .NET `System.Net.Http.HttpClient` hosted by PowerShell or `dotnet`, Node `fetch`. Run that file as the L3 operation. It requests only the exact registration/catalog metadata and the exact `.nupkg` URL, writes to staging, and installs nothing. On Windows, PowerShell-hosted `HttpClient` is always an available L3 runtime.
- **No direct shell fetch, including retries.** While any installed runtime offers an in-process HTTP API, never invoke `curl`, `wget`, `gh`, BITS, `Invoke-WebRequest`, `Invoke-RestMethod`, or another shell/CLI downloader, not even as an approved L6 retry. For exact NuGet packages this replaces the generic L6-retry route: retry a nonblocked source by re-running the same L3 program against that source, which keeps the same transport. Use an L6 CLI, with per-operation approval, only when no installed runtime offers an in-process HTTP API.
- **Never end without the verified package.** The enhancement must not complete, skip the step, terminate, or record a terminal failure until the exact-version package is downloaded and passes its source-specific integrity check. After a nonblocked failure, re-run the L3 program and continue with every independently configured same-version fallback source under its own checksum rule; discard bytes that fail integrity and download them again. If an explicit network/security-policy block or denial, a user denial of a required L6 approval, an exact version not yet published on any approved source, or repeated integrity mismatches prevent progress, never bypass that control: stop attempts only on the blocked source or denied tool, preserve state and evidence in a resumable acquisition-pending pause, ask the user for an approved additional source, credentials, a policy change, or a wait for publication, and then resume acquiring the same exact version. For exact NuGet packages, every generic "stop" or "report the blocker" outcome in the fallback policy means this pause, not the end of the run. Never report the pause as completion, success, or a terminal outcome.
For the exact unified Loom runtime package, preserve the locked package ID/version and detected RID. NuGet package bytes are checked against exact registration `catalogEntry.packageHash`, with no separate NuGet sidecar requirement; GitHub fallback bytes are checked against the exact same-version `.nupkg.sha512` link published in the selected package index. Keep source checksum authorities separate. Also validate nuspec and runtime manifest, archive safety, safe extraction, apphost, guide, cache identity, and fail closed. A successful transfer or user approval alone never proves integrity.

#### NuGet SHA-512 Troubleshooting

- Confirm the exact unified Loom runtime package ID and version from the lock, then fetch `https://api.nuget.org/v3/registration5-semver1/<lowercase-package-id>/<version>.json`. Follow the selected registration item's `catalogEntry` link and read `packageHash` from that exact catalog record. `packageHash` is Base64-encoded SHA-512; `packageSize` is a useful cross-check, not a substitute for the hash.
- Hash the exact downloaded `.nupkg` bytes, not the extracted directory or an individual package entry. In PowerShell, convert the registration hash and compare it with `Get-FileHash`:

```powershell
$expectedHex = [BitConverter]::ToString([Convert]::FromBase64String($packageHash)).Replace('-', '')
$actualHex = (Get-FileHash -LiteralPath $packagePath -Algorithm SHA512).Hash
if ($actualHex -ine $expectedHex) { throw 'The package does not match the NuGet registration SHA-512.' }
```

- On NuGet hash mismatch or unavailable registration metadata, do not extract or publish the NuGet package. Preserve package ID/version/RID, source URL, expected and actual hashes, and failure reason; never retry a blocked NuGet source through another transport. A separately configured and approved exact-version GitHub asset may be used only with its `.nupkg.sha512` link from the selected package index, after verifying the link and matching its checksum to the GitHub bytes. Do not require a NuGet sidecar or use a GitHub checksum as NuGet evidence; stop if the GitHub checksum cannot be verified.


### Verified Audit-Step Reuse

- The unified apphost route `loom.exe skill copy-audit-step` on Windows or `loom skill copy-audit-step` on Unix is a supporting artifact command, not an official run or resume. It copies only a previously verified audit step and records `artifact_origin: verified-copy` with `official_execution_evidence: false`.
- The source must contain `workflow.mermaid.md`, `workflow.html`, and `workflow.json`; existing `workflow.analysis.json`, `workflow.dataflow.json`, and `summary.json` are copied when present. Source and destination files are hash-checked, and any non-empty destination step is rejected without overwrite.
- For `run` / `resume` reuse, compare the stable workflow graph/configuration projection and reject structural drift. Compare source Mermaid/HTML with the current render: copy exact matches and regenerate changed renders from the current instance. Always write the current runtime instance's `workflow.json` and fresh analysis/dataflow files when available; record copied and replaced file names in `audit-reuse.json`.
- Every actual `run` and `resume`, including state changes, external results, gate evaluation, and event logging, remains official and must not be skipped because an audit step was copied.
### Boundary Check And Approval Gate (Compulsory)

This gate applies to every skill being enhanced under Loom Skill Orchestrator governance that this skill enhances. Both the SO skill's own execution and the skills being enhanced are compelled onto the route under Loom Skill Orchestrator governance: no next step may proceed until it has passed a boundary check on the exact external runtime workflow copy; steps that cross owners additionally require explicit approval or structured continuation for that specific next step.

- A **boundary check** is the machine-readable validation of every transition before advancing. It must confirm `guardExpression` eligibility from declared evidence (never claiming execution output already exists), and when leaving the current state it must satisfy gate predicates (`passExpression` / `succeedExpression`) over runtime evidence, plus route coverage, seam ownership, strongest-earned blocked outputs, or terminal business-output gates.
- Internal deterministic transitions — `stateUpdate`, `conditionBranch`, `memoryRead`, and native-code/tool steps whose guard/succeed predicates are machine-evaluable — are validated by the boundary check itself; they do not require a separate user approval. Owner-crossing seams DO require explicit continuation: (a) an explicit approval/instruction from the user at `AskUser` seams for declared user-owned fields or decisions, or (b) a structured non-human continuation payload whose literal `skill_hint` plus blocked step kind point to a machine-continuable seam such as `WaitResume`.
- No next step may advance on inferred intent, prose alone, a stale guide result, an unapproved draft copy, local orchestration, or direct workflow JSON edits; however, runtime bootstrap does not require an MCP startup or fragment call. No transition may claim execution output already exists before its predicates have evaluated.
- If the boundary check fails closed — missing predicates, ownership violations, governance-only evidence, an unapproved route, or a seam without explicit continuation — stop and keep that failed state. Do not fabricate success proof, switch workflow copies mid-chain, claim governed completion from a blocked payload, or substitute local execution.
- Compile-clean is only a boundary-check precondition, never approval to skip further gates. Every governed enhancement of the skill being enhanced slice must apply this gate at every transition on the same external runtime copy until final `Done`.

### Non-Negotiable Official Execution Gate

- For every full-delivery enhancement or re-enhancement under Loom Skill Orchestrator governance, direct apphost `loom.exe skill compile`/`loom skill compile` is a validation checkpoint, not an end state.
- After fresh package acquisition and guide validation, create or reuse one external runtime workflow copy and record its immutable instance identity, workflow-file path, and persisted runtime-state/session path. Compile that exact copy with the same apphost, pass the compile-boundary check, then immediately dispatch the public `loom.exe skill run`/`loom skill run` command against that copy. Every later `resume` reuses the same apphost, workflow copy, and persisted state.
- If `run` returns a runtime-owned block, pass its boundary check and continue with direct apphost `resume` against that same copy. Preserve recoverable failure history and evidence; continue until final `Done`. A blocked payload alone is never completion.
- Never claim governed completion from local orchestration, direct scripts, compile success, guide success, a materialized workflow copy, or an unresumed block. The completion report must state the direct apphost command chain, final runtime status/node, boundary-check/approval trail, event log, and audit evidence paths.
- When the official apphost cannot start, preserve failed preflight evidence and do not substitute repository DLL execution.

### Rust enhancement result fields

Use the active Lua catalog's `itemType` at each destination. Send objects in `checkedInAssets`, `source_manifest` and strategy `evidence_references`. For each individual pre-repair review or post-fix validation, send `findings` as strings with a clause summary and a reference to the full external record. The aggregate takes the complete finding objects. Keep the original report on disk in either case.

Follow [enhancer and target roots](./runtime-and-dispatch.md#enhancer-and-target-roots) for inspection, candidate compilation and delivery. At the final runtime wait, return the original `workflow_runtime_copy_json` path exactly as recorded. Do not select a new file, rewrite its path or omit it.

### Runtime-Version Semantic Drift Gate (Compulsory)

Treat every bound SO runtime version change as both a schema-contract change and an execution-semantics change. A clean `compile` result proves only that the candidate is structurally accepted; it never proves that emitters, projections, context writes, gates, or terminal outputs behave as the previous runtime did.

- Before batch enhancement or skill being enhanced edits, create a minimal three-node fixture (`seed -> behavior under test -> terminal gate`) and run two variants on the exact selected runtime: the inherited pattern and the proposed replacement. Compile and run both, inspect the terminal context and event log, and record expected versus observed values. Continue only when the replacement reaches final `Done` with the required non-empty output.
- The `0.3.282` behavior probe established that literal `updates` on `noop` and `ToolCall` do not create context values. Use `StateUpdate` or `MemoryWrite` for literal context writes. Treat `$result` as untrusted during upgrades; remove it or replace it with an explicit `outputPath`/`outputBindings` projection unless a same-version probe proves the exact result shape and target value.
- When several skills being enhanced share an obsolete pattern, prepare reusable, idempotent migration scripts before the first target run. The standard migration set covers `noop` to `stateUpdate`, missing output-family bindings, and unsupported `$result` projections. Run a dry scan across the full declared batch, preserve the candidate-file manifest and hashes, apply the scripts consistently, and then validate each changed workflow. Do not wait for each target to fail independently.
- Persist every assumption, probe fixture, command/result summary, migration manifest, decision and superseded decision under `<execution-output-root>/evidence/`. Keep `events.jsonl` and audit paths in the evidence index. Conversation text is not recoverable execution evidence.
- Final validation must return non-empty `runtime_semantic_probe_evidence`, `batch_migration_evidence`, and `decision_evidence_manifest`. The probe evidence identifies the exact runtime and both variants; batch evidence records scanned, changed, unchanged, and failed targets plus script hashes; the decision manifest records timestamps, inputs, conclusions, superseded conclusions, and artifact links.

## Runtime Mode Separation

There is one runtime mode: one exact-version self-contained package for the current product and detected RID. The host validates package identity/hash/manifest/archive safety, extracts the apphost, and executes it directly. There is no .NET host probe, framework-dependent DLL closure, `runtime resolve` command, or launch descriptor.

A fresh `loom.exe --guide`/`loom --guide` result is the first runtime operation after extraction. Validate its exact version and readable paths. After that gate, use the same apphost for schema/demo, compile, run, and resume. Any integrity, startup, or guide failure fails closed.

Runtime evidence records exact package ID/version/RID, hash, archive validation, extraction outcome, apphost path for the current run, guide JSON, and failure category. It does not record a runtime mode or launch descriptor.


## Runtime Flow

1. Classify governance state and lock the goal to skill-being-enhanced delivery.
2. Read the exact package version from the lock and derived channel; detect the current host RID.
3. Use already available host/runtime capabilities for local checks and safe extraction. For network transfer, follow the L0-L6 Dependency Acquisition Fallback Policy; shell availability does not grant permission, and runtimes or downloaders must not be installed for acquisition. After any failed request, do not automatically switch transports to repeat the same artifact/source. A nonblocked source may be retried only as an explicit L6 operation after L0-L5 are exhausted and the user approves that exact CLI action. If the source or request is explicitly blocked or denied by network/security policy, stop all attempts to that source through every transport; continue only with an independently configured and approved fallback source, otherwise stop and report the blocker. If the user denies CLI approval, stop and do not switch tools or sources to evade that decision.
4. Run top-level `loom.exe --guide` on Windows or `loom --guide` on Unix. Parse its JSON and verify the version, absolute paths, containment, and guide readability; only then enter plan mode and write the per-run plan.
5. Author or refresh the workflow template using the exact package guide/schema/demo authority and the bounded reference manifest.
6. Materialize one fresh external `WorkflowInstance` copy outside the skill folder, recording its case/run identity and persisted runtime-state path.
7. Compile the exact copy using the same apphost and review its analysis, projection, dataflow, ownership, and gate evidence.
8. Run and resume the same workflow copy with that apphost until final `Done`, passing boundary checks and owner-specific approval/continuation at each required seam.
9. Keep workflow copies, event logs, and audit artifacts outside the skill folder. MCP may support later workflow steps but is never a runtime-startup prerequisite or a second execution authority.


## Exclusive Loom Governance Completion

- The skill being enhanced states that it has switched into execution under Loom Skill Orchestrator governance.
- The skill being enhanced states in its own `SKILL.md` and applicable local workflow-authoring prompts/hints that new workflows use `Build(input)`, revisions use `Edit(workflow, input)`, the owning apphost reads external JSON and writes canonical candidates, and scripts do not embed full JSON or perform file I/O. New enhancement requires Rust and Lua 5.4. Retain C# for an existing .NET binding. The rule explicitly covers the skill's own and future workflow modifications; direct workflow JSON edits remain blocked-state-only, user-approved emergency workarounds.
- When an unstarted legacy Rust workflow is rejected before `Edit` executes, the skill and local authoring prompts also state the official version-only Build probe: export a temporary starter, run its Build with the target runtime version and unchanged graph, compile and verify semantics, and rebuild from the old flow as a reference only if the probe cannot produce an acceptable candidate. The generated export source exception is external and probe-only; existing Edit, no-direct-JSON, no-live-instance-migration, and runtime-binding rules remain in force.
- The skill being enhanced states in its own `SKILL.md` that it is forced onto the route under Loom Skill Orchestrator governance: every transition must pass a boundary check on the exact external runtime copy, then receive explicit approval or structured continuation instruction before advancing; no step may proceed on inferred intent, compile success alone, prose, or direct JSON edits.
- The skill being enhanced states in its own `SKILL.md` that direct apphost `loom.exe skill compile`/`loom skill compile` is validation evidence only and full-delivery governed completion requires the public direct apphost `run`/`resume` chain to reach final `Done` on the same runtime workflow copy.
- MCP is optional and does not block package acquisition, guide retrieval, or official execution. If a later workflow step uses MCP, bind it to the running self-contained apphost identity; MCP does not replace official direct apphost `run`/`resume`, and Web or remote transports are unsupported.
- Official run evidence comes only from Loom Skill Orchestrator workflow state, event log, and audit artifacts. The runtime-owned completion manifest may summarize that evidence for final handoff, but it does not replace or self-certify the underlying runtime evidence families.

## Reading CLI output

For machine reads of Loom stdout, set `LOOM_NO_COMPAT_HINT=1` on the child process before `--guide`, identity checks, workflow frames, Ask or progress commands. This also works with older pinned sessions. On supporting hosts, `loom --no-compat-hint <command>` is equivalent. Ordinary CLI output starts with the required Skills + Designer version and a link to update the full skill. MCP stdio is unchanged.
