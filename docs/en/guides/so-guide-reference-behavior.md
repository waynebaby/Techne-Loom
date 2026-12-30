# SkillOrchestrator Guide: Behavior And Responsibilities

[中文](../../zh-cn/guides/so-guide-reference-behavior.md) | [Hub](so-guide.md) | [Flow](so-guide-flow.md) | [Index](so-guide-reference.md) | [Root](../README.md) |

<!-- guide-version:start -->
Version: 0.5.23-beta
Build: published package 0.5.23-beta
<!-- guide-version:end -->




















































## Behavior

SO executes these step kinds directly when they are local and deterministic:

- `ToolCall`
- `StateUpdate`
- `ArtifactEmit`
- `MemoryRead`
- `MemoryWrite`

When `MemoryRead` is used to inspect checked-in assets of the skill being enhanced during re-enhancement or governance review, it must load real file snapshots instead of placeholder context copies, and every inspected asset path must remain under the declared asset root of the skill being enhanced.

SO weaves out and returns guidance for these externally owned kinds:

- `Plan`
- `ModelThink`
- `McpCall`
- `SubagentCall`
- `AskUser`
- `WaitResume`

`ConditionBranch` stays explicit in the workflow and is resolved by deterministic evaluation inside SO.

Current public runtime support note:

- The canonical wire values are `firstPass`, `whenAnyResponse`, `whenAnyPass`, `whenAllPass`, and `whenExpression`. Legacy `firstSuccess`, `firstResponse`, and `all` values require explicit migration and are rejected by current validators.
- Every `when*` group requires external steps only, even when one transition is ready. Keep ordered or synchronous work in separate `firstPass` groups.

## Responsibilities

### Caller

- Provide the workflow JSON to compile.
- When local runtime acquisition is needed, follow [Platform Detection Steps](../reference/runtime/platform-detection.md), acquire one exact self-contained SO product/RID package, and verify its registration hash or same-version release sidecar, package identity, archive safety, apphost, and guide.
- Before a new official `run`, copy checked-in source templates to a runtime temp or execution-output folder. When the workflow later blocks, `resume` must continue against that same persisted runtime copy.
- Execute the external action when SO weaves out.
- Resume SO with the structured weave-back envelope.
- Parse `<so_property>` as the authoritative SO control payload.
- Treat `<wrapped_exec>` as the streamed shell-facing wrapper surface.
- Use `transition_id`, `correlation_key`, and `payload` in the resume sidecar JSON.
- Every fan-out result must also include the matching uncompleted entry's `wait_id` from the persisted workflow's `activeWaitGroups`; never omit or reuse an ID after retries or re-entry.
- On external execution failure, send a non-empty `execution_error` and no non-empty result `payload`. This error form applies only to fan-out groups.
- Keep runtime workflow copies, event sidecars, and audit outputs outside any skill-owned directory.
- After every SO apphost call, the think-out-loud update must start with the current verified Mermaid artifact link followed immediately by a fenced `text` block with the same complete absolute path, then do the same for HTML, Analysis, and Dataflow in that order. After the four pairs, print localized `## Execution confidence: x%` and `## Estimated overall progress: x%` headings, each with one short reason or progress sentence. Use only verified current or continuity paths; report delivery failure and next action without a link. All user-facing progress, blocked, error, and completion text must use plain words in the active interaction language.
- Treat `workflow.analysis.json` as the machine-readable summary of inputs, output families, branches, loops, user seams, runtime seams, gates, and Turing-complete control risk.
- Use `loom.exe skill copy-audit-step` or `loom skill copy-audit-step` only for explicitly verified unchanged audit inputs. Its `audit-reuse.json` provenance marks copied artifacts as `artifact_origin: verified-copy` and `official_execution_evidence: false`; copied artifacts cannot replace `run`, `resume`, event-log, gate, or guide evidence.

### Author

- Encode step kinds explicitly.
- Define memory extraction hints when the next step requires context curation.
- Keep local deterministic steps free of hidden side channels.

### Outer-agent

- Consume `skill_hint` literally.
- Preserve `memory_for_next_step` across the blocked seam and its resume handoff.
- Avoid improvising beyond the contract of the blocking step.
