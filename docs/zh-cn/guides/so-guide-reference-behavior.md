# SkillOrchestrator Guide：Behavior And Responsibilities

[Hub](so-guide.md) | [Flow](so-guide-flow.md) | [Index](so-guide-reference.md) | [English](../../en/guides/so-guide-reference-behavior.md) | [根目录](../README.md)

<!-- guide-version:start -->
版本：0.5.14-beta
构建：已发布的 0.5.14-beta 包
<!-- guide-version:end -->




















































## Behavior

当步骤本地且确定时，SO 直接执行：

- `ToolCall`
- `StateUpdate`
- `ArtifactEmit`
- `MemoryRead`
- `MemoryWrite`

当 `MemoryRead` 被用于 re-enhancement 或 governance review 阶段去检查 checked-in skill being enhanced 资产时，它必须读取真实文件快照，而不是占位式 context copy，并且每一个被检查的资产路径都必须留在声明的 asset root of the skill being enhanced 之下。

遇到这些外部拥有的步骤时，SO 会 weave out，并返回指导：

- `Plan`
- `ModelThink`
- `McpCall`
- `SubagentCall`
- `AskUser`
- `WaitResume`

`ConditionBranch` 在 workflow 中保持显式，并由 SO 内部做确定性求值。

当前公开 runtime 支持说明：

- 当前支持的 canonical wire values 是 `firstPass`、`whenAnyResponse`、`whenAnyPass`、`whenAllPass` 和 `whenExpression`。旧值 `firstSuccess`、`firstResponse`、`all` 必须显式迁移；当前 validator 会拒绝这些旧值。
- 所有 `when*` group 都只能包含外部步骤，即使只有一个 transition ready 也一样。依赖顺序或同步执行的工作应拆到独立的 `firstPass` group。

## Responsibilities

### Caller

- 提供待校验的 workflow JSON。
- 如需本地 runtime，遵循[平台检测步骤](../reference/runtime/platform-detection.md)，获取一个精确版本的 self-contained SO product/RID package，并校验 registration hash 或同版本 release sidecar、package identity、压缩包安全、apphost 和 guide。
- 每次启动新的正式 `run` 前，都要先把 checked-in source template 复制到运行时 temp 或 execution-output 目录；当 workflow 之后进入 blocked，`resume` 必须继续作用于同一份已持久化的 runtime copy。
- 当 SO weave out 时执行外部动作。
- 用结构化 weave-back envelope 恢复 SO。
- 把 `<so_property>` 视为权威 SO 控制载荷。
- 把 `<wrapped_exec>` 视为面向 shell 的流式 wrapper 输出表面。
- 在 resume sidecar JSON 中使用 `transition_id`、`correlation_key` 和 `payload`。
- 每个 fan-out 结果还必须携带持久化 workflow 的 `activeWaitGroups` 中与该分支匹配的未完成条目的 `wait_id`；重试或重新进入状态后不得省略或复用旧 id。
- 外部执行失败时，提供非空 `execution_error`，且不要携带非空结果 `payload`。这种错误格式仅适用于 fan-out group。
- 让 runtime workflow copy、event sidecar 和 audit 输出都位于 skill-owned 目录之外。
- 每次 SO apphost 调用后，think-out-loud 更新先按顺序输出 Mermaid、HTML、Analysis 和 Dataflow 四组链接与路径围栏；每个 Markdown 链接后都用 `text` 围栏重复同一个完整绝对路径。之后使用当前交互语言分别输出 `## 执行信心: x%` 和 `## 预计整体进度: x%` 标题，各附一句简短原因或进度说明。只使用已验证路径；delivery 失败时说明失败和下一步，不输出链接。面向用户的进度、阻塞、错误和完成消息均使用当前交互语言的 plain words。
- 把 `workflow.analysis.json` 视为 machine-readable 摘要，用来审阅输入、输出族、分支、循环、用户 seam、运行时 seam、gate 与图灵完备控制风险。
- 只有在明确确认 audit 输入未变化时，才能使用 `loom.exe skill copy-audit-step` 或 `loom skill copy-audit-step`。它的 `audit-reuse.json` 会把复制产物标记为 `artifact_origin: verified-copy` 与 `official_execution_evidence: false`；复制产物不能替代 `run`、`resume`、事件日志、gate 或 guide evidence。

### Author

- 显式编码 step kind。
- 当下一步需要上下文提炼时，定义 memory extraction 提示。
- 保证本地确定性步骤没有隐藏侧通道。

### Outer-agent

- 字面消费 `skill_hint`。
- 在阻塞 seam 与对应的 resume handoff 之间保留 `memory_for_next_step`。
- 不要超出当前阻塞步骤契约进行即兴发挥。
