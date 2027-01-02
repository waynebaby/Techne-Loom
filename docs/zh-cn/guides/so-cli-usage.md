# Loom Skill CLI 用法

[English](../../en/guides/so-cli-usage.md) | [根目录](../README.md)

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

本文说明 Loom Skill Orchestrator 的 `loom skill` 命令入口，涵盖命令、文件输入、输出和审计行为。Loom Agent Plan-Execution Orchestrator 命令见 [Loom Agent CLI 用法](ao-cli-usage.md)。Agent 和 Skill 是同一公开 CLI 与 runtime package 系列下的独立模块。

统一 Loom runtime package 为每个受支持 RID 提供一个 `loom` apphost。Windows 和 Unix 都通过 `loom skill` 调用本模块。package 选择和完整性校验见[平台检测步骤](../reference/runtime/platform-detection.md)；CLI 不提供 runtime resolve 命令或 DLL 启动模式。

## 命令

| 命令 | 必填参数 | 可选参数 | 作用 |
| --- | --- | --- | --- |
| `--help` | 无 | 无 | 打印 usage 与校验产物说明 |
| `loom --guide`（顶层命令） | 无 | 无 | 返回包含精确版本、文档根目录、guide 路径及 workflow contract 文档路径的 JSON |
| `mcp stdio` | 无 | 无 | 启动本机按行传输的 JSON-RPC MCP server |
| `mcp generate-config` | `--output-file` | `--format vscode\|claude`、`--server-name`、`--force` | 根据当前运行 apphost identity 生成可选 MCP 配置 |
| `loom ask start`（顶层命令） | `--contract-file` | 无 | 无需 workflow，启动独立结构化提问会话 |
| `loom ask result`（顶层命令） | `--ask-id` | 无 | 立即读取独立提问状态、类型化答案和回执 |
| `loom ask wait`（顶层命令） | `--ask-id` | `--wait-timeout-seconds` | 等待独立提问提交；默认先等 5 分钟，之后每分钟检查一次 |
| `--patch` | `--patch-content-file`、`--patch-target`、`--from-line`、`--to-line` | 无 | 从外部 patch 文件替换一个闭区间行范围 |
| `--schema-demo-output` | `<directory>` | 无 | 写出 workflow schema、demo JSON 和生成的 C# 合同文件 |
| `--workflow-script` | `--mode`、`--input-file`、`--output-file` | `--script-file`（build/edit 必填）、`--base-workflow-file`、`--verify-script`、`--reference-workflow-file`、`--verification-output-file`、`--audit-output`、`--workspace-root` | 将 draft workflow 导出为 C# builder 源码，或执行磁盘上的 workflow Build/Edit 脚本 |
| `skeleton-check` | `--workflow-file`、`--skeleton-file` | 无 | 检查独立阶段骨架与所属 workflow 是否一致 |
| `phase-compile` | `--workflow-file`、`--skeleton-file`、`--fragment-file`、`--phase-id`、`--output-file` | 无 | 对一个隔离阶段执行静态校验 |
| `impact` | `--previous-workflow-file`、`--previous-skeleton-file`、`--candidate-workflow-file`、`--candidate-skeleton-file`、`--output-file` | `--previous-result-file`、`--candidate-result-file`、`--changed-phase-id`（可重复） | 比较结构化变更并确定需要重验的阶段 |
| `merge` | `--workflow-file`、`--skeleton-file`、`--result-file`（可重复）、`--output-file` | 无 | 用通过校验的阶段结果写入新 candidate |
| `compile` | `--workflow-file` | `--audit-output`、`--workspace-root` | 校验 SO workflow、输出编译反馈和审计视图，并返回 workflow JSON 文件路径而不内联完整 JSON |
| `run` | `--workflow-file` | `--context-file`、`--operation-id`、`--audit-output`、`--workspace-root` | 运行 workflow，直到阻塞或完成；`--context-file` 中的已声明且非 runtime-owned 字段会替换对应 context 值 |
| `resume` | `--workflow-file`，以及 `--result-file`、`--ask-id`、`--offline-submission-file` 中的一个 | `--wait-for-ask`、`--wait-timeout-seconds`（与 `--ask-id` 一起使用）；`--operation-id`（仅与 `--result-file` 一起使用）、`--audit-output`、`--workspace-root` | 可先等待 AskUser 提交，再由所属 runtime 校验回执并恢复 workflow |
| `copy-audit-step` | `--source-step`、`--workflow-id`、`--sequence`、`--action`、`--audit-output`、`--reason`、`--verified-by` | 无 | 带 provenance 复制经过验证的审计文件；不推进 workflow 状态 |
| `status` | `--workflow-file` | 无 | 输出当前 workflow 状态 |
| `inspect-workflow` | `--workflow-file` | 无 | 返回绝对 workflow JSON 文件路径和大小元数据，不打印文件内容 |
| `inspect-workflow-fragment` | `--workflow-file` | `--operation-id`、`--json-pointer`、大小限制 | 返回有界摘要或片段 |
| `inspect-contract-fragment` | `--workflow-file` 或 `--contract-file` | `--json-pointer`、大小限制 | 为诊断读取有界 contract 片段 |
| `inspect-events` | `--workflow-file` | 无 | 打印事件 sidecar |
| `ls` | 可选路径 | 无 | 运行内建示例 workflow |

有界片段读取的大小参数为 `--max-bytes`、`--max-array-items`、`--max-object-properties` 和 `--max-depth`。不指定 `--json-pointer` 时，workflow 检查返回摘要；指定后返回选定的有界片段。`--max-bytes` 默认上限为 262,144 字节（256 KiB），适用于 `inspect-workflow-fragment` 和 `inspect-contract-fragment`；单次读取需要更大上限时，可传入 `--max-bytes 524288`（512 KiB）。

`inspect-contract-fragment` 按原始 JSON 片段的 UTF-8 字节数计算 `returnedBytes`，计入内部空白和转义。所选值深度为零。超出字节数、数组项数、对象属性数或深度限制时会拒绝读取并指出具体限制。合同片段不会截断后按成功返回。

成功的 `compile` 会返回精简 JSON 引用，包含绝对路径 `workflow_json_file`、`workflow_json_bytes` 和 `compile_audit_path`。`inspect-workflow` 返回已有文件路径和大小。两条命令都不会内联完整 workflow JSON；只有确实需要完整文档时才读取返回路径。

## 文件输入

每个 `*-file` 参数都是已有文件的路径，不接受内联内容。调用命令前必须准备并关闭完整输入集，包括脚本、JSON、workflow、objective、context 和 resume result。CLI 会先校验输入；输出路径由 CLI 创建和写入。

## 分阶段 Workflow 设计

只统计已编写状态。少于 40 个已编写 `StateNode` 的 workflow 使用整体设计路线；达到 40 个时，先创建并冻结类型化的 `loom.workflow-skeleton.v1`，再编写隔离阶段。每阶段以 25 个已编写状态为软上限。整条路线都使用同一个 `loom` apphost，并通过 `loom skill` 调用本模块命令。

`skeleton-check` 检查骨架与 workflow 是否一致。`phase-compile` 只检查单个片段的图、表达式、投影和已声明接口；不会运行命令、HTTP、AskUser 或 subagent。集中汇总接口变更请求并更新骨架，然后运行 `impact`。Impact 比较结构化定义和依赖，不比较哈希。只重验受影响阶段及已证明的依赖项；所有权或依赖关系未知时，必须完整重验。

`merge` 要求每个预期阶段恰好有一个通过的结果，并写入新的 candidate。随后通过 `loom skill compile` 校验这个精确的 candidate。不得修改或迁移正在运行的 `WorkflowInstance`。每阶段最多修复三次，合并后完整 compile 最多修复两轮；达到任一上限时，保留证据并请求明确决定。

Designer 返回链接到现有 `static-contract-review.json` 中 `phaseDesignEvidence` 的 `phase_design_evidence`。详细阶段证据保留在该记录中，不新增第四份报告。骨架、片段、结果、candidate 和审计文件都放在 skill bundle 之外。共享规则见[Workflow 模型](../architecture/workflow-model.md)，Agent 命令见 [Agent CLI 用法](ao-cli-usage.md)。

```powershell
.\loom.exe skill skeleton-check --workflow-file candidate.json --skeleton-file workflow-skeleton.json
.\loom.exe skill phase-compile --workflow-file candidate.json --skeleton-file workflow-skeleton.json --fragment-file phase-01.json --phase-id p01 --output-file phase-01.result.json
.\loom.exe skill impact --previous-workflow-file previous.json --previous-skeleton-file previous-skeleton.json --candidate-workflow-file candidate.json --candidate-skeleton-file workflow-skeleton.json --output-file impact.json
.\loom.exe skill merge --workflow-file candidate.json --skeleton-file workflow-skeleton.json --result-file phase-01.result.json --result-file phase-02.result.json --output-file merged-candidate.json
.\loom.exe skill compile --workflow-file merged-candidate.json --audit-output audit\merged-candidate
```

Unix 通过 `./loom skill` 执行本模块命令。

## 实验性片段设计

向 Planner 或 Designer 交接时，可用 `fragment-design prompt --objective-file <path> [--session-dir <path>]`。输出区分新建与编辑，指向目标文件，并在编辑时给出当前代数、授权摘要，以及包含同代工作流和完整授权范围的交接文件。业务仍以原有 SKILL 的要求与证据为准。

从空白开始时，把蓝图 JSON 和片段文件放在同一目录下。将 `schema` 设为 `loom.workflow-fragment-blueprint.v1`，填写 `instanceId`，并在 `states`、`transitions`、`groups`、`gates` 和 `routes` 数组中列出片段相对路径。这些数组可以从空开始。状态和转移片段沿用模型的 `$kind` 判别字段。状态片段把分组成员交由 `{ "stateId": "...", "group": {...} }` 形式的文件定义。Gate 和路由分别使用 `{ "id": "...", "gate": {...} }` 与 `{ "id": "...", "route": {...} }`。

随设计进展填写 `startNodeId`、可选的 `endNodeId`、`contractBinding` 和归属模块要求的工作流标识。`fragment-design check --design-file <path>` 报告缺失引用和局部 C# 诊断。`fragment-design build --design-file <path> [--audit-output <directory>]` 组合强类型文件，归属模块编译成功后返回候选。蓝图本身是设计输入。

复查时使用 `--cache-dir` 传入上一轮返回的 `cache_dir`，可以复用通过的表达式检查。目录应保留在同一个可信本地系统账户下。结果提供本轮实际检查数 `checked_expression_count` 和复用数 `reused_expression_count`。表达式、位置、context catalog、编译器和引用程序集的标识均须匹配。编辑会话内，仅修改说明可复用已绑定的归属验证。改变拓扑或 gate 逻辑时重新执行归属验证。构建与组合仍执行完整的归属编译。

此试点用于修改与当前 apphost 版本匹配的完整草稿或尚未启动的 SO 模板。根据原有 SKILL 及其业务契约确定允许修改的片段 ID。对照原要求审核 gate 谓词修改，保留 SKILL 已规定的人工审批。

```mermaid
flowchart LR
    A["📄 读取原草稿和授权范围"] --> B["🔒 冻结通过验证的版本"]
    B --> C["🛠 应用授权范围内的编辑文件"]
    C --> D{"🔎 由 SO 验证"}
    D -->|通过| B
    D -->|失败| C
    B --> E["📦 组合并编译独立候选"]
```

此图说明设计流程。📄 和 🛠 表示文件操作，🔎 表示验证，🔒 表示编辑锁，📦 表示已编译的候选。

```text
loom skill fragment-design start --workflow-file <draft.json> --scope-file <scope.json>
loom skill fragment-design status --session-dir <session_dir>
loom skill fragment-design edit --session-dir <session_dir> --edit-file <edit.json>
loom skill fragment-design compose --session-dir <path> [--audit-output <directory>]
```

范围文件是片段 ID 数组。每项都有 `kind` 和 `owner`，分组还需要以 `slot` 指定 group ID。例如 `[{"kind":"state","owner":"state.start"}]` 允许修改该状态的说明。

编辑文件包含 `expectedGeneration`、`reason` 和 `edit` 对象。试点支持以下编辑字段。

| `edit.kind` | 字段 |
| --- | --- |
| `state-description` | `stateId`、`description`（字符串或 null） |
| `transition-target` | command transition 的 `transitionId`、`targetStateId` |
| `group-links` | `stateId`、`groupId`、有序的 `transitionIds` |
| `gate-predicate` | `gateId`、`source`（C# 谓词） |

每次内容变化会推进会话代数，并为修订后的片段更新编辑锁。内容相同的编辑保留当前代数。旧代数的编辑请求会失败。源草稿、归属 SKILL 的 context catalog 或 SO 版本变化后，需要创建新会话。返回的 `session_dir` 应留在同一个可信本地系统账户下。会话快照记录设计历史。组合命令通过与 `loom skill compile` 相同的 SO 编译后返回独立的 `candidate_file` 和 `compile_audit_path`。发布和执行继续遵守归属 SKILL 的业务契约。

## Workflow Script 模式

`--mode export` 从 `--input-file` 读取符合条件的 draft 或未启动 workflow JSON，并通过 `--output-file` 写出 `Edit(WorkflowInstance, WorkflowScriptInput)` C# 起始脚本；该模式不使用 `--script-file`。`--mode build` 执行包含 `Build(WorkflowScriptInput)` 的磁盘脚本以新建 workflow。`--mode edit` 执行包含 `Edit(WorkflowInstance, WorkflowScriptInput)` 的磁盘脚本，并从 `--base-workflow-file` 读取外部 base JSON。Build 和 edit 需要 `--script-file` 与 workflow-script 输入文件；edit 还需要 `--base-workflow-file`。调用 apphost 前，先把所有输入文件完整写入磁盘。

Rust 的 `--mode export` 生成同时包含 `Build(input)` 和 `Edit(workflow, input)` 的 Lua 起始脚本。新建 Lua 草稿使用 `Build(input)`；只有目标 runtime 接受的草稿才使用 `Edit`。上述 C# 签名用于 .NET 路线。.NET 兼容运行时也支持显式选择 Lua 5.4。编写和执行期间保持所选实现与绑定一致。

Package 中的 `workflow-instance-builder.csx.md` 是 Markdown 参考文本，不是可执行文件。新建 workflow 使用 `Build`；目标 runtime 接受的草稿修订使用 `Edit`。脚本和候选 JSON 应放在 skill bundle 之外。普通手写脚本不得嵌入完整 workflow JSON 或执行文件 I/O：apphost 会读取并反序列化外部 base JSON，并写出规范候选。Authoring 和 compile 必须使用同一个精确版本的 apphost。完整的中英 authoring route 见[使用指南](skill-usage.md)。

### 升级未启动的旧版 Rust workflow

如果较新的 Rust apphost 在执行 `Edit` 前就拒绝较旧、尚未启动的 `rust-so` 草稿，先用目标 apphost 的 `--mode export` 生成临时 Lua 起始脚本，再用目标 runtime 版本和未改动的图结构执行其中的 `Build`。用同一个 apphost compile 候选并验证行为。若通过，保留原图结构，避免大规模重写。CLI 或输入错误应在对应失败层修复；只有目标 Build 因图与目标 contract 不兼容而无法生成或 compile 可接受的候选时，才按目标 schema 重建，并只把旧 workflow 当作行为参考。保持原文件不变。这条路径不能用于已启动的 workflow；已启动实例继续用原 apphost 和精确版本恢复。Exporter 生成的脚本只是临时 probe 工件。

```sh
loom skill --workflow-script --mode export --input-file <old-unstarted-workflow.json> --output-file <external-upgrade.lua>
loom skill --workflow-script --mode build --script-file <external-upgrade.lua> --input-file <target-build-input.json> --output-file <target-candidate.json>
loom skill compile --workflow-file <target-candidate.json> --audit-output <external-audit-root>
```

Build input 应依据目标 apphost 当前 workflow-script contract 准备，并包含精确的 `rust-so` runtime version 和 Lua 5.4 script binding。Windows 上通过 `loom.exe` 执行同样的命令。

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
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --ask-id <ask-id>
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --offline-submission-file submission.json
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
.\loom.exe skill --schema-demo-output outputs\schema-demo
.\loom.exe skill compile --workflow-file my-skill--so-template.json --audit-output outputs\audit
.\loom.exe skill mcp generate-config --output-file outputs\mcp.json --format vscode
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --ask-id <ask-id>
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --offline-submission-file submission.json
```

Unix 使用 `./loom --guide` 查看共享指南，并通过 `./loom skill` 前缀调用 Skill Orchestrator 命令。运行 `./loom skill --help` 可核实精确已安装版本的模块命令范围。

## 输出形状与执行状态

`so` 会把套壳执行输出与 SO 自己的控制数据分开。AO 与 SO property envelope 都使用 `type`、`timestampUtc` 和 `payload` 外层字段；`current_step_kind` 使用 PascalCase 值，例如 `WaitResume`。即使 workflow 正在等待，`status` 也返回退出码 0；`run` 和 `resume` 到达外部等待边界时返回 3；操作失败时返回 2。错误 frame 包含 `code`、`field`、`expected` 和 `actual` 诊断信息。

- 外部命令的流式输出按逐行 XML-like 片段发到 stdout：
  `<wrapped_exec>`
  `<commandline>...</commandline>`
  `<exectionstream>`
  `...持续流出的输出行...`
  `</exectionstream>`
  `</wrapped_exec>`
- SO 的状态、阻塞指导和最终结果元数据按如下形式输出：
  `<so_property>`
  `{json}`
  `</so_property>`

这样既能让 shell 里看到持续流出的 wrapped output，也能让 SO 的建议保持 machine-readable。

`<so_property>` 内部的 JSON 采用 snake_case 字段；`loom.exe skill resume --result-file` / `loom skill resume --result-file` 读取的 envelope 需要包含 `transition_id`、可选 `correlation_key`、Plan 结果使用的 `result_id` 以及 `payload`。每个 fan-out 结果还必须携带持久化 workflow 中当前条目的 `wait_id`。外部执行失败时，增加非空 `execution_error`，且不要提供非空结果 payload。

## 审计输出

编译反馈使用 `workflow.compile-feedback.v1`。成功的 compile、run 和 resume 会在 `{output}/wf-{wfid}/step-{seq}-{action}/` 写入审计文件。Compile 不会覆盖已有文件，编译失败也不会生成占位渲染。提供 `--workspace-root` 时，已验证的 Mermaid、HTML 以及生成时才有的 Analysis/Dataflow 会镜像到 workspace，供编辑器打开。交付 metadata 会报告 `workspace_mirror` 或带有 `mirror_error` 的 `runtime_path_only`；镜像失败时原 runtime 路径仍可用。

## 相关文档

- [SO Guide](so-guide.md)
- [Ask User 指南](ask-user-guide.md)
- [AO CLI 用法](ao-cli-usage.md)
