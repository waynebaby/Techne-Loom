# 使用 Techne Loom Skills

[English](../../en/guides/skill-usage.md) | [根目录](../README.md)

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

这是一份面向操作者的 Techne Loom skill 使用入口文档。

## 先选对 Skill

按不确定性和风险选择入口。`/loom-skill-enhancement` 是 **enhancing skill**，负责把确定型需求变成受 Loom Skill Orchestrator 治理的 skill。`/loom-plan-execution` 在路线仍然探索时使用 **Loom Agent Plan-Execution Orchestrator**。

| 需求 | 从这里开始 |
| --- | --- |
| 把简短指令交给已有宿主使用 | Agent Skills：`SKILL.md`、`AGENTS.md` 或宿主原生 plugin surface |
| 创建或升级确定型 skill | `/loom-skill-enhancement`（enhancing skill） |
| 使用已经有治理 workflow 的 skill | 被增强的 skill，也就是受 Loom Skill Orchestrator 治理的 skill |
| 跨 agent 的业务输入优先用统一 AskUser 表单收集；它是 agent-facing 结构化澄清与决策的默认入口，不要求 workflow | `/loom-ask-user` |
| 在路线还不确定时进行探索 | `/loom-plan-execution` 与 Loom Agent Plan-Execution Orchestrator |

图中的 emoji 和文字共同表达语义，颜色只做辅助，不是唯一含义来源。

```mermaid
flowchart TD
    A["🧭 Intake<br/>接入请求"] --> B{"❓ Route known?<br/>路线是否已经明确?"}
    B -- "Yes<br/>是" --> C["⚙️ Use the skill being enhanced<br/>使用被增强的 skill"]
    B -- "No<br/>否" --> D["📝 /loom-skill-enhancement<br/>enhancing skill"]
    D --> E["📜 Bind SO contract<br/>绑定 SO 版本与 workflow 契约"]
    E --> F["⚙️ Compile, review, run, resume<br/>编译、审查、运行、恢复"]
    F --> G["✅ Governed skill<br/>受 Loom Skill Orchestrator 治理的 skill"]
    B -- "Exploratory<br/>仍需探索" --> H["🔎 /loom-plan-execution<br/>Loom Agent Plan-Execution Orchestrator"]
    H --> I["🧭 Plan and compare frontiers<br/>规划并比较下一步路线"]
    I --> J{"❓ Outside action needed?<br/>是否需要外部动作?"}
    J -- "Yes<br/>是" --> K["🚧 Weave out<br/>织出并保存同一次执行"]
    K --> L["🔁 Weave back<br/>用结构化数据织回"]
    L --> I
    J -- "No<br/>否" --> M["✅ Verified result<br/>可核验的业务结果"]

    classDef intake fill:#e0f2fe,stroke:#0284c7,color:#0c4a6e;
    classDef design fill:#dcfce7,stroke:#16a34a,color:#14532d;
    classDef runtime fill:#dbeafe,stroke:#2563eb,color:#1e3a8a;
    classDef decision fill:#fef3c7,stroke:#a16207,color:#713f12;
    classDef blocked fill:#fee2e2,stroke:#dc2626,color:#7f1d1d;
    classDef contract fill:#f8fafc,stroke:#94a3b8,color:#334155;
    classDef done fill:#ede9fe,stroke:#7c3aed,color:#4c1d95;
    class A intake;
    class D,I design;
    class C,F,H,L runtime;
    class B,J decision;
    class K blocked;
    class E contract;
    class G,M done;
    subgraph legend["Legend<br/>图例"]
        LE1["🧭 intake / 接入"]
        LE2["📝 enhancement / 增强"]
        LE3["⚙️ runtime action / 运行时动作"]
        LE4["❓ decision / 决策"]
        LE5["🚧 blocked / boundary<br/>阻塞 / 边界"]
        LE6["✅ completion / 完成"]
    end
    class LE1 intake;
    class LE2 design;
    class LE3 runtime;
    class LE4 decision;
    class LE5 blocked;
    class LE6 done;
```

## 先选对入口

| 场景 | 应该使用 | 先读什么 | 正式运行面 |
| --- | --- | --- | --- |
| 路线还不清晰，需要探索 | `/loom-plan-execution` | `packages.released.zh-CN.md` 或 `packages.beta.zh-CN.md`，再读精确统一 Loom runtime package 返回的 guide | Windows 使用 `loom.exe agent run` / `loom.exe agent resume`；Unix 使用 `loom agent run` / `loom agent resume` |
| 创建或升级确定型 skill | `/loom-skill-enhancement` | 统一 Loom runtime package index，再读精确统一 Loom runtime package 返回的 guide | 增强后 Windows 使用 `loom.exe skill run` / `loom.exe skill resume`，Unix 使用 `loom skill run` / `loom skill resume`；`compile` 只是校验 |
| 默认用一个表单收集跨 agent 问题 | `/loom-ask-user` | [XO Ask 指南](ask-user-guide.md) | 通过唯一顶层 `loom ask` 入口一次提交问题，不需要 workflow。 |
| skill 已经有治理 workflow | 被增强的 skill | 它的 `SKILL.md` 和 `assets/so-workflow/so-package-lock.json` | Windows 使用 `loom.exe skill run` / `loom.exe skill resume`，Unix 使用 `loom skill run` / `loom skill resume`，并针对外部 workflow copy 执行 |

## 读取大型 JSON 文件

处理大于 16 KiB（16,384 UTF-8 字节）的 JSON 时，默认只检查任务所需内容：

- 使用搜索或正则表达式定位目标 key 或路径，然后读取有限的行范围，并仅在需要时扩大范围。
- 对压缩为单行的 JSON 或不适合按行截取的内容，使用 JSON Pointer 或结构化解析器提取所需子树。
- 只有用户明确要求，或完整文档校验确有需要时，才读取整个 JSON 文档。
- 此规则适用于 JSON 数据；`.agent.md` 角色契约仍须完整读取。

## XO Ask 消费方边界

`XO Ask` 是 AO 或 SO runtime binary 中的共享 ask 能力，不是第三个产品。`/loom-ask-user` 与 `AskUser` workflow node 是独立的并列消费者：

| 消费方 | 职责 | 是否需要 workflow？ |
| --- | --- | --- |
| `/loom-ask-user` | 返回会话答案与回执，或返回带警告且无回执的无人值守答案 | 不需要 |
| `AskUser` node | 把结果映射到 workflow context，并交给所属 runtime resume | 只有 node 适配路径需要 |

Skill 与 node 不调用、也不依赖彼此。面向 agent 的结构化问题默认使用 `/loom-ask-user`。只有当 workflow 自己拥有用户答案，并且必须映射回同一个 `WorkflowInstance` 时，才使用 `AskUser` node；runtime-owned facts 和 artifact paths 仍属于 runtime-owned boundary。

由 `/loom-skill-enhancement` 创建或更新的目标 skill，也会在自己的 `SKILL.md`、发起提问的本地 agent 和 workflow 调用提示中继承无人值守的 AskUser 偏好。宿主明确声明 autopilot 时，若不要求真正的用户批准，优先使用同一个活动会话由 runtime 返回的 HTTP 地址；如果该地址不可用，则不阻塞交互，而是返回有依据的 agent 生成答案，并警告这些答案未经用户确认。可写时，将用户不在的说明放进调用方提供的 additional context，或在会话启动前写入已有 question `context`；不要修改活动会话的契约。如果需要真正的用户批准，不得提交 agent 生成的批准或消耗当前会话。不得伪造 workflow 回执或用户批准：如果仍需要有效回执或真正的批准，workflow 必须继续等待。普通交互行为保持不变。

## 依赖获取策略

所有 skill 使用同一获取顺序：L0 已有本地 artifact/cache；L1 Agent/Host 受控 fetch；L2 已安装的 `nuget.exe`（仅精确 NuGet package）；L3 已有 runtime 的进程内 HTTP API；L4 已知且获准的 GitHub Release MCP asset；L5 其他已批准 Host/MCP 来源；最后才是 L6 通用 network CLI，并且必须在 L0-L5 不可用后获得针对该操作的明确用户批准。

PowerShell `Invoke-WebRequest`/`Invoke-RestMethod`、`curl`、`gh`、`wget`、BITS tools/cmdlets 以及同类第一方或第三方下载 CLI 都属于 L6。不得为获取依赖而安装 runtime 或 downloader。请求失败后，不要自动切换传输方式重试同一个 artifact/source；来源被阻止或拒绝后，必须停止通过所有传输方式访问该来源，只有存在独立配置并获准的来源时才可继续。用户批准不能覆盖 host 安全策略，也不能保证安全告警不会触发。

对 `/loom-ask-user`、`/loom-plan-execution`、`/loom-skill-enhancement` 以及由 `/loom-skill-enhancement` 创建或更新的每个 skill，允许并且必须下载缺失的精确版本 NuGet package；本地缺失绝不能结束运行，也不允许替换版本。在 L3，agent 使用已安装 runtime 的进程内 HTTP API（由 PowerShell 或 `dotnet` 承载的 .NET `HttpClient`，或 Node `fetch`），而不是直接调用 `curl` 或 PowerShell web cmdlet；重试也使用同一个 API。只有没有任何已安装 runtime 提供进程内 HTTP API 时，才使用已批准的 L6 CLI。在精确版本 package 下载并验证通过之前，运行绝不完成、跳过或终止：遇到安全策略阻止或拒绝、用户拒绝 L6 批准、精确版本尚未发布，或完整性反复不匹配时，绝不绕过这些控制，只让运行进入可恢复的暂停，并向用户请求获准的后续方式；这种暂停绝不能报告为完成。

开发支持参考的 hash 可以在生成时作为可选 metadata 记录；消费端不得计算、比较、重新认证、检查 freshness 或用它作为 gate。精确 package SHA-512 与目标业务契约要求的 artifact hash 仍必须校验。详细顺序与流程见 [XO Ask 指南](ask-user-guide.md)。

## Workflow Runtime 准备规则

以下准备步骤适用于运行 AO/SO workflow 的 skill 和可选 `AskUser` node 适配器，不是 standalone XO Ask 的前置条件。

1. 获取 runtime 前先执行[平台检测步骤](../reference/runtime/platform-detection.md)。
2. 根据 lock 绑定一个精确 product/RID package。校验 package hash，并让 `--guide`、`compile`、`run` 和 `resume` 始终使用同一个 apphost。
3. 在规划或修改 skill deliverables 前，先得到 fresh `--guide` 结果。
4. runtime copy、audit output、event sidecar 和 compile artifact 放在 skill 目录之外。
5. 新建 beta Lua workflow 时，使用 `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]`，它按 lock 选择 template 并启动外部副本。若分开执行，先将 template 复制一次到 skill 目录外，再运行 `loom skill compile --workflow-file <path>` 和 `loom skill run --workflow-file <path>`。`compile` 只校验；只有 `run` 和 `resume` 执行 workflow。 跨技能增强时，`--skill-root` 指向已安装的 `loom-skill-enhancement` 目录。上下文文件的 `target_skill_path` 填写另一个技能的绝对目录，该目录直接包含 `SKILL.md`。只有增强器自我增强时才省略此字段。工作流副本须存放在两个技能目录之外。

跨技能增强使用 `target_skill_enhancement`。评审角色说明和运行会话归增强器所有。Designer 按目标技能的模板和契约生成独立候选，编译时只提交该候选。`workflow_file`、`workflow_runtime_copy_json` 和事件日志始终对应原增强会话。完成增强不会自动授权执行目标业务。

## 版本匹配的 Workflow Builder 与契约参考

新建 Rust 工作流使用同版本 apphost 和 Lua 5.4 的 `Build(input)`；目标 runtime 接受的 Rust 草稿可使用 `Edit(workflow, input)`。较旧且未启动的 Rust 草稿如果在 Edit 执行前被拒绝，先按 [旧版 Rust 升级路径](so-cli-usage.md) 做版本号最小 Build probe。以下 C# 构建说明只适用于 .NET 会话。Workflow JSON 仍是持久化 `WorkflowInstance` 的规范形式。新 workflow 使用 `Build(WorkflowScriptInput input)`；兼容的修订使用 `Edit(WorkflowInstance workflow, WorkflowScriptInput input)`。Designer 编写 C# source，而不是 workflow JSON。选定的 apphost 在需要时读取外部 JSON，为脚本提供类型化对象，并写出候选 JSON。不要让模型直接生成完整 workflow JSON、在 C# 中嵌入完整 JSON 文档，或在脚本中读写文件、反序列化 JSON。

Exporter 和受限 Roslyn host 编译在 runtime 中。每个已发布 runtime package 都携带版本匹配的 `docs/contracts/index.md`、fenced Abstractions 参考（`.cs.md`）以及 builder 模板（`workflow-instance-builder.csx.md`）。Package 不得包含独立 `.cs` 或 `.csx` 示例文件。

整个操作只选择一个精确版本的 AO 或 SO apphost；AO 和 SO 仍是互相独立的产品。读取该 apphost 新鲜的 `--guide` JSON，并使用返回的 `contract_docs_root`、`contract_index_path` 和 `builder_template_path`。验证这些路径可读、位于 package 文档布局范围内，并与 apphost 版本一致。先读 index，再只在 `contract_docs_root` 内跟随其链接。`.cs.md` 页面和 `.csx.md` 中 fenced 的模板都只是参考文本；不要直接执行 Markdown fence。

新建 workflow 时编写 `Build` 脚本。修订现有 draft 时，可直接编写 `Edit` 脚本，或从 draft 导出一个 `Edit` 起始脚本。所有文件都放在外部运行目录：

```text
<selected-ao-or-so-apphost> --workflow-script --mode build --script-file <external-build.csx> --input-file <workflow-script-input.json> --output-file <external-workflow.json>
<selected-ao-or-so-apphost> --workflow-script --mode export --input-file <draft-workflow.json> --output-file <external-edit.csx>
<selected-ao-or-so-apphost> --workflow-script --mode edit --base-workflow-file <draft-workflow.json> --script-file <external-edit.csx> --input-file <workflow-script-input.json> --output-file <external-workflow.json>
<selected-ao-or-so-apphost> compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>
```

`--mode export` 从 `--input-file` 读取符合条件的 draft 或未启动 workflow JSON，并生成 `Edit` 入口点的 C# source；它不会把 JSON 读入或嵌入脚本。`--mode edit` 会先读取并反序列化外部 `--base-workflow-file`，再调用脚本。Authoring 和 compile 必须使用同一个 apphost 与精确版本。只有同 apphost compile 成功后，才能接受 apphost 生成的 JSON；AO/SO 现有生命周期和治理规则保持不变。

> 以下是解释性 authoring route，不是 runtime compile evidence。

```mermaid
flowchart LR
    A["👤 Workflow 设计请求"] --> B["⚙️ 绑定一个精确 AO 或 SO apphost"]
    B --> C["📖 读取新鲜 --guide 和 package 路径"]
    C --> D["📚 读取 contract index、链接的 .cs.md 和 fenced workflow-instance-builder.csx.md 模板"]
    D --> E{"🧭 新建 workflow 或修订？"}
    E -->|"新建"| F["✍️ 编写 Build(WorkflowScriptInput)"]
    E -->|"修订"| G["✍️ 编写 Edit(WorkflowInstance, WorkflowScriptInput)"]
    D -->|"可选修订起始脚本"| H["🔄 将外部 draft 导出为 Edit 脚本"]
    H --> G
    F --> I["🏗️ 执行 --mode build"]
    G --> J["🛠️ 使用外部 base JSON 执行 --mode edit"]
    I --> K["📦 Apphost 写出候选 JSON"]
    J --> K
    K --> L["✅ 使用同一个 apphost compile"]
    L -->|"通过"| M["📦 保留规范 workflow JSON"]
    L -->|"修复"| E
    C -->|"文档缺失或版本不匹配"| X(["🛑 停止并报告版本 blocker"])
    classDef request fill:#172554,stroke:#60a5fa,color:#eff6ff
    classDef authority fill:#312e81,stroke:#a78bfa,color:#f5f3ff
    classDef edit fill:#78350f,stroke:#fbbf24,color:#fffbeb
    classDef validated fill:#14532d,stroke:#4ade80,color:#f0fdf4
    classDef blocked fill:#7f1d1d,stroke:#f87171,color:#fef2f2
    class A,B request
    class C,D authority
    class F,G,H,E edit
    class I,J,K,L,M validated
    class X blocked
```

颜色图例：🟦 请求与运行时选择；🟪 版本化 package 权威参考；🟨 C# authoring source；🟩 已生成并校验的 JSON；🟥 版本或参考阻塞状态。
## `/loom-plan-execution`

当路线需要探索、澄清、比较 frontier 或在确定型工作之前交接时，使用这个入口。

### 输入

- 至少 10 行非空内容的丰富 plan，或详细 plan 文件路径
- 请求语言
- 可选 audit output 根目录

### 正式运行

```powershell
.\loom.exe --guide
.\loom.exe agent compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>
.\loom.exe agent run --workflow-file <external-workflow.json>
.\loom.exe agent resume --workflow-file <external-workflow.json> --result-file <result.json>
# Unix 请使用 `ao` apphost。
```

`--guide`、`compile`、`prompt-plan` 和 `prompt-replan` 用于准备或恢复；只有 `run` 与 `resume` 算作 AO 正式运行。

## `/loom-skill-enhancement`

使用这个 **enhancing skill** 创建或升级 **被增强的 skill**。

### 输入

- 被增强的 skill 路径或仓库路径
- 确定型目标或升级请求
- 本次请求的 skill 变更项
- 来自 lock 和 version block 的精确 SO 版本
- 可选 context file 与 audit output 根目录

### 受治理路线

```mermaid
sequenceDiagram
    participant Caller as "👤 Caller<br/>调用方"
    participant Enhance as "📝 Enhancing skill<br/>增强入口"
    participant SO as "⚙️ SkillOrchestrator<br/>确定型运行时"
    participant Review as "💬 Review and repair<br/>审查与修复"
    participant Skill as "✅ Skill being enhanced<br/>被增强的 skill"

    Caller->>Enhance: Provide goal and requested changes<br/>提供目标与变更项
    Enhance->>SO: Bind version and capture guide<br/>绑定版本并读取 guide
    SO->>SO: Compile workflow template<br/>编译 workflow template
    SO->>Review: Expose Mermaid, HTML, and contract evidence<br/>提供 Mermaid、HTML 与契约证据
    Review-->>SO: Structured findings and repair decision<br/>返回结构化 findings 与修复决定
    SO->>SO: Run the same external workflow copy<br/>运行同一份 external workflow copy
    SO-->>Caller: Blocked seam when outside information is needed<br/>需要外部信息时在 seam 处阻塞
    Caller->>SO: Resume with structured payload<br/>用结构化 payload resume
    SO->>Skill: Publish governed skill deliverables<br/>产出受治理 skill deliverables
```

正式成功路径必须持续通过 Windows 的 direct `loom.exe skill run` / `loom.exe skill resume`，或 Unix 的 `loom skill run` / `loom skill resume`，直到产生最终完成证据。

### 命名 Agent 不可用时

按 `/loom-skill-enhancement` 的 [Named Agent Resolution 规则](../../../.agents/skills/loom-skill-enhancement/SKILL.md#named-agent-resolution) 和仓库 [Subagent Authority Rules](../../../.github/instructions/loom-skill-governance.instructions.md#subagent-authority-rules) 处理；`/loom-plan-execution` 使用相同的 [Named Agent Resolution 规则](../../../.agents/skills/loom-plan-execution/SKILL.md#named-agent-resolution)。宿主是否注册某个 Agent 只决定调度方式，不会取代或取消被点名 `.agent.md` 的契约。调度前，先用文件 frontmatter 中的精确 `name` 对照宿主已注册的 Agent 列表。skill 自带的 `assets/agents/` 文件通常不会被注册，因此名字不在列表中、`agent not found`、unknown agent、子代理工具没有 `agentName` 参数、或请求被默认 Agent 悄悄接手，都按"未注册"处理，并在同一步改走 driver 路线。driver 必须是能编辑和验证的通用 Agent，不能是只读 Agent，也不能用名字相近的 Agent 替代。向它提供精确名字、文件链接，以及以下二选一：文件全文（inline），或不附加哈希的文件路径（path-only），由 driver 自己读完整个文件并先复述 frontmatter 中的名字。同时提供 reference manifest、runtime inputs 和预期输出契约，较大的输入只给路径。408、请求体过大或超时属于传输失败，不代表 Agent 不存在；改用 path-only 重试一次。回退到 driver 不需要用户批准。只有契约文件缺失或有歧义，或没有 driver 能完成所需的设计、审查、修复或验证工作时，才在该步骤停止并报告阻塞；不要声称交接成功，也不要继续依赖该结果的工作。完全不用子代理、直接在主对话里做该角色的工作，必须得到用户明确批准。

### 增强技能 Agent 合同

每个链接都指向完整的 checked-in `.agent.md` 契约。调度时使用相对于当前 `/loom-skill-enhancement` skill 根目录的 `assets/agents/` 路径；并向 Agent 或 generic driver 提供文件全文和所需输入。

| Agent 合同 | Skill 内调用路径 | 职责 |
| --- | --- | --- |
| [loom-skill-enhancement-workflow-designer.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-workflow-designer.agent.md) | `assets/agents/loom-skill-enhancement-workflow-designer.agent.md` | 设计或修改受治理 workflow graph。 |
| [loom-skill-enhancement-mcp-startup.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-mcp-startup.agent.md) | `assets/agents/loom-skill-enhancement-mcp-startup.agent.md` | guide capture 后按需配置可选 MCP。 |
| [loom-skill-enhancement-scope-input-output-analysis.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md) | `assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md` | 分析范围、输入、输出和业务交付物。 |
| [loom-skill-enhancement-route-gate-analysis.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md) | `assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md` | 分析分支、循环、ownership join 和必需检查。 |
| [loom-skill-enhancement-evidence-node-map-analysis.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md) | `assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md` | 将 workflow 节点映射到交付物和证据。 |
| [loom-skill-enhancement-reenhancement-conflict-judgment.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md) | `assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md` | 为再次增强选择局部修补、重构或重新生成模板。 |
| [loom-skill-enhancement-skill-markdown-gap-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md) | `assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md` | 对照当前 guide 审查 SKILL.md 治理文案。 |
| [loom-skill-enhancement-package-lock-gap-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md) | `assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md` | 对照 guide 和绑定版本审查精确统一 Loom runtime lock。 |
| [loom-skill-enhancement-workflow-governance-gap-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md) | `assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md` | 对照当前 guide 审查 workflow governance 资产。 |
| [loom-skill-enhancement-weave-out-subagent-fit-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md) | `assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md` | 判断某个 handoff 是否需要独立的本地 Agent 契约。 |
| [loom-skill-enhancement-review-findings-aggregator.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-review-findings-aggregator.agent.md) | `assets/agents/loom-skill-enhancement-review-findings-aggregator.agent.md` | 汇总并行 findings，不执行修复。 |
| [loom-skill-enhancement-review-fix-loop.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-review-fix-loop.agent.md) | `assets/agents/loom-skill-enhancement-review-fix-loop.agent.md` | 协调已接受的问题修复与修复后就绪证据。 |

### 示例

```text
/loom-skill-enhancement
Language: zh-cn
被增强的 skill: {agentskillfolder}/my-skill
Goal: 把这个确定型 skill 纳入 Loom Skill Orchestrator governance
Requested skill changes:
- 刷新 SKILL.md 治理文案
- 在 <execution-output-root>/plan/skill-plan.md 生成 runtime-owned plan
- 创建或刷新 assets/so-workflow/my-skill--so-template.json
- 对齐 assets/so-workflow/so-package-lock.json
```

## 继续阅读

- [Loom Agent Plan-Execution Orchestrator Guide](ao-guide.md)
- [SkillOrchestrator Guide](so-guide.md)
- [Loom Skill 增强调用示例](../examples/skill-enhancement-calls.md)
- [结构化 AskUser 指南](ask-user-guide.md)
- [Workflow 术语](../architecture/workflow-terminology.md)
- [受 Loom Skill Orchestrator 治理的 Skill 运行示例](../examples/so-enhanced-skill-run.md)
