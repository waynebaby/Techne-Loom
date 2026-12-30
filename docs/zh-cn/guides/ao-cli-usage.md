# Loom Agent CLI 用法

[English](../../en/guides/ao-cli-usage.md) | [根目录](../README.md)

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

本文说明 Loom Agent Plan-Execution Orchestrator 的 `loom agent` 命令入口，涵盖命令、文件输入、输出和审计行为。Loom Skill Orchestrator 命令见 [Loom Skill CLI 用法](so-cli-usage.md)。Agent 和 Skill 是同一公开 CLI 与 runtime package 系列下的独立模块。

统一 Loom runtime package 为每个受支持 RID 提供一个 `loom` apphost。Windows 和 Unix 都通过 `loom agent` 调用本模块。package 选择和完整性校验见[平台检测步骤](../reference/runtime/platform-detection.md)；CLI 不提供 runtime resolve 命令或 DLL 启动模式。

## 片段设计

`loom agent fragment-design` 支持与 [SO 片段设计](so-cli-usage.md#实验性片段设计) 相同的草稿编辑命令、范围文件和编辑文件。使用示例时，将命令入口改为 `loom agent`。草稿应绑定当前 AO 版本。AO 验证基线和每个发生变化的候选，组合时保存 AO 编译证据。会话与归属模块绑定。

## 命令

| 命令 | 必填参数 | 可选参数 | 作用 |
| --- | --- | --- | --- |
| `--help` | 无 | 无 | 打印 usage 与校验产物说明 |
| `loom --guide`（顶层命令） | 无 | 无 | 返回包含精确版本、文档根目录、guide 路径及 workflow contract 文档路径的 JSON |
| `mcp stdio` | 无 | 无 | 启动本机按行传输的 JSON-RPC MCP server |
| `loom ask start`（顶层命令） | `--contract-file` | 无 | 无需 workflow，启动独立结构化提问会话 |
| `loom ask result`（顶层命令） | `--ask-id` | 无 | 立即读取独立提问状态、类型化答案和回执 |
| `loom ask wait`（顶层命令） | `--ask-id` | `--wait-timeout-seconds` | 等待独立提问提交；默认先等 5 分钟，之后每分钟检查一次 |
| `--patch` | `--patch-content-file`、`--patch-target`、`--from-line`、`--to-line` | 无 | 从外部 patch 文件替换一个闭区间行范围 |
| `--schema-demo-output` | `<directory>` | 无 | 写出 workflow schema、demo JSON 和生成的 C# 合同文件 |
| `--workflow-script` | `--mode`、`--input-file`、`--output-file` | `--script-file`（build/edit 必填）、`--base-workflow-file`、`--verify-script`、`--reference-workflow-file`、`--verification-output-file`、`--audit-output`、`--workspace-root` | 将 draft workflow 导出为 C# builder 源码，或执行磁盘上的 Build/Edit 脚本 |
| `skeleton-check` | `--workflow-file`、`--skeleton-file` | 无 | 检查独立阶段骨架与所属 workflow 是否一致 |
| `phase-compile` | `--workflow-file`、`--skeleton-file`、`--fragment-file`、`--phase-id`、`--output-file` | 无 | 对一个隔离阶段执行静态校验 |
| `impact` | `--previous-workflow-file`、`--previous-skeleton-file`、`--candidate-workflow-file`、`--candidate-skeleton-file`、`--output-file` | `--previous-result-file`、`--candidate-result-file`、`--changed-phase-id`（可重复） | 比较结构化变更并确定需要重验的阶段 |
| `merge` | `--workflow-file`、`--skeleton-file`、`--result-file`（可重复）、`--output-file` | 无 | 用通过校验的阶段结果写入新 candidate |
| `compile` | `--workflow-file` | `--audit-output`、`--workspace-root` | 校验 AO workflow、输出编译反馈和审计视图，并返回 workflow JSON 文件路径而不内联完整 JSON |
| `prompt-plan` | `--objective-file` | `--context-file` | 输出 AO planner prompt，用于编写 WorkflowInstance |
| `prompt-replan` | `--workflow-file`、`--tbr-id` | `--objective-file` | 为现有 workflow 输出 replanner prompt |
| `run` | `--workflow-file` | `--context-file`、`--operation-id`、`--audit-output`、`--workspace-root` | 运行 workflow，直到阻塞或完成 |
| `resume` | `--workflow-file`，以及 `--result-file`、`--ask-id`、`--offline-submission-file` 中的一个 | `--wait-for-ask`、`--wait-timeout-seconds`（与 `--ask-id` 一起使用）；`--operation-id`（仅与 `--result-file` 一起使用） | 可先等待 AskUser 提交，再由所属 runtime 校验回执并恢复 workflow |
| `status` | `--workflow-file` | 无 | 输出当前 workflow 状态 |
| `inspect-workflow-fragment` | `--workflow-file` | `--operation-id`、`--json-pointer`、大小限制 | 返回摘要或一个有界 workflow 片段 |
| `inspect-contract-fragment` | `--workflow-file` 或 `--contract-file` | `--json-pointer`、大小限制 | 为诊断读取有界 contract 片段 |

有界片段读取的大小参数为 `--max-bytes`、`--max-array-items`、`--max-object-properties` 和 `--max-depth`。不指定 `--json-pointer` 时，workflow 检查返回摘要；指定后返回选定的有界片段。`--max-bytes` 默认上限为 262,144 字节（256 KiB），适用于 `inspect-workflow-fragment` 和 `inspect-contract-fragment`；单次读取需要更大上限时，可传入 `--max-bytes 524288`（512 KiB）。

`inspect-contract-fragment` 按原始 JSON 片段的 UTF-8 字节数计算 `returnedBytes`，计入内部空白和转义。所选值深度为零。超出字节数、数组项数、对象属性数或深度限制时会拒绝读取并指出具体限制。合同片段不会截断后按成功返回。

成功的 `compile` 会输出精简 JSON 引用，其中包含绝对路径 `workflow_json_file`、`workflow_json_bytes` 和 `compile_audit_path`。完整 workflow 保存在可读取的审计 `workflow.json` 备份中，不会内联到 stdout。

## 文件输入

每个 `*-file` 参数都是已有文件的路径，不接受内联内容。调用命令前必须准备并关闭完整输入集，包括脚本、JSON、workflow、objective、context 和 resume result。CLI 会先校验输入；输出路径由 CLI 创建和写入。

## 分阶段 Workflow 设计

只统计已编写状态。少于 40 个已编写 `StateNode` 的 workflow 使用整体设计路线；达到 40 个时，先创建并冻结类型化的 `loom.workflow-skeleton.v1`，再编写隔离阶段。每阶段以 25 个已编写状态为软上限。整条路线都使用同一个 `loom` apphost，并通过 `loom agent` 调用本模块命令。

`skeleton-check` 检查骨架与 workflow 是否一致。`phase-compile` 只检查单个片段的图、表达式、投影和已声明接口；不会运行脚本、HTTP、AskUser 或 subagent。集中汇总接口变更请求并更新骨架，然后运行 `impact`。Impact 比较结构化定义和依赖，不比较哈希。只重验受影响阶段及已证明的依赖项；所有权或依赖关系未知时，必须完整重验。

`merge` 要求每个预期阶段恰好有一个通过的结果，并写入新的 candidate。随后通过 `loom agent compile` 校验这个精确的 candidate。不得修改或迁移正在运行的 `WorkflowInstance`。每阶段最多修复三次，合并后完整 compile 最多修复两轮；达到任一上限时，保留证据并请求明确决定。

Designer 返回链接到现有 `static-contract-review.json` 中 `phaseDesignEvidence` 的 `phase_design_evidence`。详细阶段证据保留在该记录中，不新增第四份报告。骨架、片段、结果、candidate 和审计文件都放在 checked-in skill bundle 之外。共享规则见[Workflow 模型](../architecture/workflow-model.md)，Skill 命令见 [Skill CLI 用法](so-cli-usage.md)。

```powershell
.\loom.exe agent skeleton-check --workflow-file candidate.json --skeleton-file workflow-skeleton.json
.\loom.exe agent phase-compile --workflow-file candidate.json --skeleton-file workflow-skeleton.json --fragment-file phase-01.json --phase-id p01 --output-file phase-01.result.json
.\loom.exe agent impact --previous-workflow-file previous.json --previous-skeleton-file previous-skeleton.json --candidate-workflow-file candidate.json --candidate-skeleton-file workflow-skeleton.json --output-file impact.json
.\loom.exe agent merge --workflow-file candidate.json --skeleton-file workflow-skeleton.json --result-file phase-01.result.json --result-file phase-02.result.json --output-file merged-candidate.json
.\loom.exe agent compile --workflow-file merged-candidate.json --audit-output audit\merged-candidate
```

Unix 通过 `./loom agent` 执行本模块命令。

## Workflow Script 模式

`--mode export` 从 `--input-file` 读取符合条件的 draft 或未启动 workflow JSON，并通过 `--output-file` 写出 `Edit(WorkflowInstance, WorkflowScriptInput)` C# 起始脚本；该模式不使用 `--script-file`。`--mode build` 执行包含 `Build(WorkflowScriptInput)` 的磁盘脚本以新建 workflow。`--mode edit` 执行包含 `Edit(WorkflowInstance, WorkflowScriptInput)` 的磁盘脚本，并从 `--base-workflow-file` 读取外部 base JSON。Build 和 edit 需要 `--script-file` 与 workflow-script 输入文件；edit 还需要 `--base-workflow-file`。调用 apphost 前，先把所有输入文件完整写入磁盘。

Rust 的 `--mode export` 生成 Lua `Edit(workflow, input)` 起始脚本。新建 Lua 草稿使用 `Build(input)`。上述 C# 签名用于 .NET 路线。beta 的 .NET 运行时也支持显式选择 Lua 5.4。编写和执行期间保持所选实现与绑定一致。

Package 中的 `workflow-instance-builder.csx.md` 是 Markdown 参考文本，不是可执行文件。新建 workflow 必须使用 `Build`，修订必须使用 `Edit`。脚本和候选 JSON 应放在 skill bundle 之外。脚本不得嵌入完整 workflow JSON 或执行文件 I/O：apphost 会读取并反序列化外部 base JSON，并写出规范候选。Authoring 和 compile 必须使用同一个精确版本的 apphost。完整的中英 authoring route 见[使用指南](skill-usage.md)。
## 文件编辑

对于文件编辑接口，`--patch` 在 GitHub Copilot 场景下，只要满足适用条件就直接使用；在其他平台或工具场景下，把它视为常规补丁应用失败后的命令行兜底。目标文件必须已存在；`--from-line` 与 `--to-line` 使用 1 基、闭区间行号；当 `--to-line` 超出 EOF 时会自动按最后一行处理；若 patch 内容文件为空，则语义是删除指定行段。

## 独立 Ask User

现有 AO/SO binary 中的共享 XO Ask 有两个平级使用方：独立于 workflow 的 `/loom-ask-user` skill，以及可选的 workflow `AskUser` 节点。XO 是 AO 或 SO 的简称，不是第三个产品。独立提问不要求或修改 `WorkflowInstance`，也不需要等待状态、context 字段或 workflow resume。

当前源码实现了 `loom ask start`、`loom ask result` 和 `loom ask wait`。启动前先在磁盘上准备完整的问题合同。`ask result` 立即读取当前状态；`ask wait` 返回提交后的类型化答案和回执，默认先等待 5 分钟，之后每分钟检查一次。使用前仍应通过精确 apphost 的 `--help` 核实旧版已发布 package 是否支持这些命令。

对于 workflow 中的问题，由所属产品校验回执、映射答案并恢复 workflow。可在 resume 中使用 `--ask-id <id> --wait-for-ask`（或在 MCP 中设置 `wait_for_ask: true`），由 runtime 在不持有 workflow 文件锁时等待提交，再校验并恢复。共享 ask worker 从不锁定、修改或恢复 workflow。

## 结构化 AskUser 恢复

执行 workflow-file resume 时，必须且只能提供一种输入来源：

- `--result-file` 保留现有结果 envelope 路径。结构化 `AskUser` 的原始答案必须改用经过校验的回执或离线提交。
- `--ask-id` 应用 ask worker 已保存并校验的回执。
- `--offline-submission-file` 导入离线表单下载的带版本 JSON。

回执模式使用回执或提交中携带的 operation ID，不接受 `--operation-id`。离线提交使用以下形状；`answers` 以稳定的 question ID 为键：

```json
{
  "schemaVersion": 1,
  "askId": "<ask-id>",
  "expectedGeneration": 4,
  "operationId": "<operation-id>",
  "answers": {
    "question-id": {
      "value": "approved",
      "skipped": false,
      "attachmentIds": []
    }
  }
}
```

离线 HTML 副本包含已有附件的元数据；下载的 JSON 会保留附件 ID，但不含元数据或字节。离线副本无法下载已有附件，也无法上传新附件。

```powershell
.\loom.exe agent resume --workflow-file workflow.json --ask-id <ask-id>
.\loom.exe agent resume --workflow-file workflow.json --offline-submission-file submission.json
```

## Guide 输出

Windows 直接运行 `loom.exe --guide`；Unix 运行 `loom --guide`。每个 apphost 只输出一个 JSON 对象：

```json
{
  "version": "<package-version>",
  "docs_root": "<absolute-docs-root>",
  "guide_path": "<absolute-guide-path>"
}
```

命令不接受额外参数。读取返回的 `guide_path`；只有 guide 尚未回答问题时才检查 `docs_root`。失败 stderr 不能作为 guide evidence。

## 直接运行 Apphost

```powershell
.\loom.exe --guide
.\loom.exe ask start --contract-file questions.json
.\loom.exe ask result --ask-id <ask-id>
.\loom.exe ask wait --ask-id <ask-id>
.\loom.exe agent --schema-demo-output outputs\schema-demo
.\loom.exe agent compile --workflow-file workflow.json --audit-output outputs\audit
.\loom.exe agent run --workflow-file workflow.json --context-file context.json --operation-id run-001
.\loom.exe agent resume --workflow-file workflow.json --result-file resume.json --operation-id resume-001
.\loom.exe agent resume --workflow-file workflow.json --ask-id <ask-id>
.\loom.exe agent resume --workflow-file workflow.json --offline-submission-file submission.json
```

Unix 使用 `./loom --guide` 查看共享指南，并通过 `./loom agent` 前缀调用 AO 命令。运行 `./loom agent --help` 可核实精确已安装版本的模块命令范围。

## 输出形状与执行状态

AO 控制状态以 `<ao_property>{json}</ao_property>` 的形式输出，payload 使用 snake_case 字段。外层 frame 使用 `type`、`timestampUtc` 和 `payload`；AO 与 SO 的 `current_step_kind` 都使用 PascalCase，例如 `WaitResume`。即使 workflow 正在等待，`status` 也返回退出码 0；`run` 和 `resume` 到达外部等待边界时返回 3；操作失败时返回 2。错误 frame 包含 `code`、`field`、`expected` 和 `actual` 诊断信息。按 repo 术语，`loom.exe agent run` / `loom agent run` 可能会 weave out，而 `loom.exe agent resume` / `loom agent resume` 是 weave-back 入口。canonical 的 `--workflow-file` run、resume、status 和 prompt-replan 路径都是 sessionless 的：workflow JSON 及其 `.events.jsonl` sidecar 负责保存状态，MCP/CLI 进程可以随时结束。Plan 结果 envelope 必须带非空 `result_id`；重复提交同一个 Plan 结果不会产生副作用。旧 session 形式仍作为兼容路径保留。当 AO 需要 workflow JSON 时，由调用 agent 先编写该文件，再使用 `loom.exe agent compile` / `loom agent compile` 做校验。Compile 不会覆盖已有 audit artifact 文件，而是直接失败。旧版 AO snapshot 仅在 `context` 为空时可用于只读编译渲染；带 context 值的 snapshot 必须迁移为通过 `contractBinding` 指向所属 `contract.json` 的 `WorkflowInstance`。

`loom agent resume --result-file` 读取包含 `transition_id`、可选 `correlation_key` 和 `payload` 的 JSON envelope。Plan 结果必须携带非空 `result_id`；每个 fan-out 结果还必须携带持久化 workflow 中当前条目的 `wait_id`。外部执行失败时，提供非空 `execution_error`，且不要提供非空结果 payload。

## 审计输出

编译反馈使用 `workflow.compile-feedback.v1`。成功的 compile、run 和 resume 会在 `{output}/wf-{wfid}/step-{seq}-{action}/` 写入审计文件。Compile 不会覆盖已有文件，编译失败也不会生成占位渲染。提供 `--workspace-root` 时，已验证的 Mermaid、HTML 以及生成时才有的 Analysis/Dataflow 会镜像到 workspace，供编辑器打开。交付 metadata 会报告 `workspace_mirror` 或带有 `mirror_error` 的 `runtime_path_only`；镜像失败时原 runtime 路径仍可用。

## 相关文档

- [AO Guide](ao-guide.md)
- [Ask User 指南](ask-user-guide.md)
- [SO CLI 用法](so-cli-usage.md)
