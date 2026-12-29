# Workflow JSON 契约

[English](../../en/architecture/json-contract.md) | [根目录](../README.md)

canonical JSON 契约是跨生态、跨调用方的可移植层。

像 **weave out**、**weave back** 这样的 repo 级编织术语统一定义在 [Workflow 术语](workflow-terminology.md) 中；这一页保留 JSON 契约名本身。

## 契约目标

- 在不绑定具体 host 的前提下编码 workflow 结构。
- 保留显式 step kind、状态、历史、产物与等待信息。
- 同时支持 SO 的确定性执行和 AO 的控制态交换。

## 最低方向

- 一个 workflow instance 至少包含标识、节点、当前位置、上下文、历史和状态。
- step 或 transition kind 在序列化形式中保持显式。
- block 返回必须是 machine-first payload，并带 required input 契约。在 repo 术语里，这就是 weave-out surface。
- AO 的 resume 输入与 SO 的外部步骤结果都应使用结构化 envelope，而不是只靠自然语言回传。在 repo 术语里，这些 envelope 就是 weave-back surface。

## 当前公开契约分层

### Workflow file

- 当前持久化 workflow file 使用 camelCase 属性名。
- 多态 task node 通过 `$kind` 进行区分。
- 嵌套 `context`、command parameters 以及 side-loaded object 值在 round-trip 后，应该仍然表现为 dictionary/list，而不是裸 `JsonElement`。

### AO 与 SO 控制载荷

- `<ao_property>` 与 `<so_property>` JSON envelope 都使用 camelCase 外层字段：`type`、`timestampUtc`、`payload`。公开 workflow payload 使用稳定的 snake_case 字段；`current_step_kind` 使用 PascalCase 值，例如 `WaitResume`。错误 payload 带有包含 `code`、`field`、`expected` 和 `actual` 的 `diagnostic` 对象。
- SO payload 使用 snake_case 字段，例如 `workflow_file`、`event_log_file`、`current_node_id`、`required_inputs` 和 `memory_for_next_step`。

### SO resume envelope

- `loom.exe skill resume --result-file` / `loom skill resume --result-file` 当前期望读取一个带 `transition_id`、可选 `correlation_key` 和 `payload` 的 JSON 对象。
- 每个 fan-out 结果都必须携带持久化 workflow 的 `activeWaitGroups` 中与该分支匹配的未完成条目的 `wait_id`。`execution_error` 用于报告外部执行失败，不能与非空 `payload` 同时出现，必须提供 `wait_id`，且仅适用于 fan-out group。
- 外部步骤的 `outputBindings` 必须明确来源：`$result` 表示选中的结果（若设置则为 `resumeOutputKey` 对应值），`$context:<path>` 读取已有 workflow context，`$payload:<path>` 读取本次 resume payload 中已声明的路径。`$payload:` 仅适用于外部步骤，路径必须同时声明在 `requiredInputs` 和 `context_fields` 中。

## 当前 runtime 保证

- 来自 workflow 文件、context 文件和 result sidecar 的嵌套 JSON 对象，会在求值前规范化成 runtime dictionary/list。
- 模型里存在但 runtime 尚未实现的语义必须显式失败，而不是静默降级。
- workflow file 与 CLI sidecar 相关，但它们不是同一个无差别 JSON 面。

## 当前范围边界

- 当前公开 SO runtime 只支持一套完整物化的 workflow file 契约。
- 它还没有把每一种 CLI sidecar 都单独暴露成独立 schema artifact。
- 当前 Agent control payload 通过 `loom agent` 提供；具体行为以精确 runtime 的 fresh guide 和 compile/run evidence 为准。

schema 与具体示例已记录在参考文档中。版本相关的 workflow 契约应以精确发布 runtime 的 guide 和生成的 schema/demo 为准。
