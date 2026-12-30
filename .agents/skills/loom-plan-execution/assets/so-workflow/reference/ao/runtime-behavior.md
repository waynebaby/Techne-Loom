# AO Runtime Behavior Reference Copy

<!-- loom-document-copy:start -->
- source_document: `tools/linux-x64/docs/en/guides/ao-guide-reference-behavior.md`
- source_reference_path: `docs/en/guides/ao-guide-reference-behavior.md`
- source_package_id: `Techne.Loom.Runtime.linux-x64`
- source_package_rid: `linux-x64`
- source_product: `ao`
- source_channel: `beta`
- source_version: `0.5.22-beta`
- source_sha256: `4fcfba904c96ae9973bc21e3b7ba07ddb4ea3ba87fd268edcf32ea937c9abdd9`
- source_package_sha512: `IW0vR4bIoyiFQ5c7nHksJERU1a6HvqbEpGyxxuVhzT5QNxkyGq1nUbAuE0zhjgaO0Cj1nSWDV4evg835/S4lBQ==`
- target_bound_version: `0.5.22-beta`
- content_mode: `full-document`
- artifact_origin: `verified-copy`
- content_authority: `published-package`
- authority_scope: `target-local exact published package copy; fresh published-runtime guide_path remains authoritative`
- refresh_policy: `refresh this copy, its manifest, the node map, and the package lock together when the bound AO version changes`
<!-- loom-document-copy:end -->

This target-local file is the complete AO behavior page extracted from the exact published runtime package.

# Loom Agent Plan-Execution Orchestrator Guide: Behavior And Responsibilities

[Hub](https://github.com/waynebaby/Techne-Loom/blob/341c8f95863d56af7fb57caf54b05cf1d6ed96ee/docs/en/guides/ao-guide.md) | [Flow](https://github.com/waynebaby/Techne-Loom/blob/341c8f95863d56af7fb57caf54b05cf1d6ed96ee/docs/en/guides/ao-guide-flow.md) | [Index](https://github.com/waynebaby/Techne-Loom/blob/341c8f95863d56af7fb57caf54b05cf1d6ed96ee/docs/en/guides/ao-guide-reference.md) | [Root](https://github.com/waynebaby/Techne-Loom/blob/341c8f95863d56af7fb57caf54b05cf1d6ed96ee/docs/en/README.md) |

<!-- guide-version:start -->
Version: 0.5.22-beta
Build: published package 0.5.22-beta
<!-- guide-version:end -->




















































## Behavior

AO should:

- inspect current context
- expand or refine the workflow frontier
- choose among clarification, probing, delegation, replanning, or completion
- persist decisions, artifacts, and blocked-payload metadata
- keep a mutable workflow file plus an append-only event or snapshot log
- generate AO-owned planner/replanner prompt text from code when callers ask for prompt-plan or prompt-replan support surfaces
- express weave-out requests for external comparison, planning, or similar analysis through explicit blocked-payload fields rather than hiding them in opaque prose
- reject resume envelopes whose `transition_id` does not match the currently blocked workflow seam as recorded by the pending payload fields
- treat session metadata as explicit CLI input when needed instead of depending on hidden host state

AO should not:

- impersonate a deterministic skill executor
- hide control state inside narrative-only text
- collapse every decision into one opaque prompt roundtrip
- hide or bypass the documented CLI control surface with private wrappers
- treat prompt-plan or prompt-replan as official AO run surfaces equal to run/resume

## Responsibilities

### Caller

- Provide the objective and current known context.
- When a local runtime is needed, follow [Platform Detection Steps](https://github.com/waynebaby/Techne-Loom/blob/341c8f95863d56af7fb57caf54b05cf1d6ed96ee/docs/en/reference/runtime/platform-detection.md) and acquire one exact self-contained AO product/RID package. Verify the registration hash or same-version release sidecar, package identity, archive safety, apphost, and guide before first use.
- Execute external actions requested by AO.
- Resume AO with structured results.
- AO fan-out results use the workflow-file resume route; the session-based route rejects `wait_id` and `execution_error`.
- Every workflow-file fan-out result must include the current uncompleted entry's `wait_id` from the persisted workflow's `activeWaitGroups`; missing or stale IDs are rejected.
- On external execution failure, add a non-empty `execution_error` and do not include a non-empty `payload`. These fields apply to workflow-file fan-out; session-based resume rejects them.
- Preserve `session_id` between turns.
- Keep a stable session directory and pass it through `--session-dir`.
- Keep `--session-dir` outputs and any `--audit-output` outside skill-owned directories.
- After every `loom agent` call, the think-out-loud update must start with the current verified Mermaid artifact as a Markdown link immediately followed by a fenced `text` block containing the same normalized `/` path, then repeat that link-and-fence pair for HTML, Analysis, and Dataflow in that order. After the four pairs, print localized `## Execution confidence: x%` and `## Estimated overall progress: x%` headings, each with one short reason or progress sentence. Use only paths verified by the current call or the latest verified continuity set; state that the render is unchanged for `not_emitted`, and report the failure and next action without a link for `delivery_failed`. A Mermaid card or notification supplements this block and never replaces it. All user-facing progress, blocked, error, and completion text must use plain words in the active interaction language; do not lead with workflow-only labels such as `FPx` or `xxx_preflight_xxx`, and keep exact identifiers in technical details.

### Author

- Define how control-state files are stored and surfaced.
- Keep AO outputs machine-first and stable.
- Keep weave-out requests, their current wire fields, and their event-log traces visible rather than hidden in private heuristics.

### Outer-agent

- Decide whether to accept AO's proposed frontier.
- Preserve artifact references and blocked-payload context across resumes.
- Treat AO as the exploratory coordinator, not as the place to execute SO-owned deterministic work.
- When a pre-authored AO workflow file is needed, generate JSON matching the AO snapshot schema, then validate it with the direct `loom.exe agent compile` or `loom agent compile` apphost command.
- Keep audit artifacts, intermediate workflow materializations, and conversation-referenceable outputs under a runtime temp root, repo-root temp root, or an explicit user-chosen execution output root, never under a skill folder by default.

### Schema And Demo Export

Use the exact runtime to write the current workflow schema contract and a compile-ready demo as a pair:

```powershell
.\loom.exe agent --schema-demo-output outputs\schema-demo
```

The .NET C# export is described below. Rust exports `workflow.schema.json`, `workflow.demo.json`, `workflow.input.json`, `contract.json`, `workflow.model.lua`, `workflow.demo.lua` and `workflow.demo.verify.lua`. Use the matching apphost to compile `workflow.demo.json`. The command writes the complete set `workflow.schema.json`, `workflow.demo.json`, `workflow.model.cs`, `workflow.demo.cs`, and `workflow.demo.verify.cs`. The two executable examples are ordinary `.cs` files: pass their paths to `--script-file` and `--verify-script`; no project file or external C# script runtime is required. Use the same runtime to validate the generated demo with `compile --workflow-file <path>`. Keep these generated files outside skill folders unless they are explicitly requested deliverables.

```guide-template
.\loom.exe agent compile \
  --workflow-file ao-plan.json \
  --audit-output outputs/audit
```

`ao-plan.json` can stay as a checked-in or exchanged source artifact, but `outputs/audit` should resolve outside any skill folder.

```guide-template
.\loom.exe agent run \
  --objective-file objective.md \
  --context-file context.json \
  --session-dir outputs/sessions \
  --audit-output outputs/audit
```

`outputs/sessions` and `outputs/audit` must live outside any skill-owned directory so AO runtime state does not dirty checked-in skill assets.

```guide-template
.\loom.exe agent resume \
  --session-dir outputs/sessions \
  --session-id 20260609010101_abc12345 \
  --result-file latest-boundary-result.json
```

Resume must point back to the same external session directory, not to a path under a skill folder.

```guide-checklist
- objective is explicit
- when the caller wants a reusable AO workflow snapshot artifact, the calling agent authors that AO workflow JSON file before validation handoff
- compile writes Mermaid Markdown and HTML validation outputs before execution handoff
- session_id is preserved by caller
- session directory is stable and writable
- session directory and audit output stay outside skill folders
- artifact references are durable
- caller can resume with structured data
- control outputs are persisted for audit
- documented CLI control path is preserved
- weave-out requests are expressed explicitly, not hidden in prose
- audit and intermediate outputs stay in temp-root or explicit execution-output locations outside skill folders by default
- compile must fail instead of overwriting pre-existing artifact files
```
