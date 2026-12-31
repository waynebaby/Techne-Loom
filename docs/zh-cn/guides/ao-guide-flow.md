# Loom Agent Plan-Execution Orchestrator Flow

[English](../../en/guides/ao-guide-flow.md) | [Hub](ao-guide.md) | [Reference](ao-guide-reference.md) | [根目录](../README.md)

<!-- guide-version:start -->
版本：0.5.26-beta
构建：已发布的 0.5.26-beta 包
<!-- guide-version:end -->



















































## 用途

这页只保留 Loom Agent Plan-Execution Orchestrator 的最短操作路径。固定的 `ao-guide.md` 是 guide hub；完整契约、示例或反模式请阅读 [AO Guide 完整参考](ao-guide-reference.md)。

## 流程

AO 是处理不确定性的 plan-execution 路线。它保持同一份 external workflow instance，让调用方完成计划、探查、weave out 和 weave back。

图例：`🧭` 接入，`📜` 契约，`🔎` 规划/研究，`⚙️` 运行时，`🚧` 阻塞边界，`🔁` 恢复，`🧾` 证据，`✅` 完成，`❓` 决策。

```mermaid
flowchart TD
    A["🧭 Classify business outcome<br/>判断业务结果"] --> B["📜 Acquire exact AO RID package<br/>获取精确 AO RID 包"]
    B --> C["⚙️ Fresh loom.exe --guide<br/>读取 fresh guide"]
    C --> D["🔎 Generate plan or reuse WorkflowInstance<br/>生成 plan 或复用 WorkflowInstance"]
    D --> E["⚙️ Compile the same external workflow<br/>编译同一份 external workflow"]
    E --> F["⚙️ Run the same workflow instance<br/>运行同一份 workflow instance"]
    F --> G{"❓ Did AO weave out?<br/>AO 是否 weave out?"}
    G -- "Yes<br/>是" --> H["🚧 Preserve boundary and required inputs<br/>保存 boundary、frontier 与 required inputs"]
    H --> I["🔎 Perform outside action<br/>执行具体外部动作"]
    I --> J["🔁 Resume with structured payload<br/>用 transition_id、correlation_key、payload 恢复"]
    J --> F
    G -- "No<br/>否" --> K{"❓ Deliverables verifiable?<br/>业务交付物是否可核验?"}
    K -- "No<br/>否" --> D
    K -- "Yes<br/>是" --> L["🧾 Record workflow, event, audit evidence<br/>记录 workflow、event 与 audit evidence"]
    L --> M["✅ Completed plan-execution run<br/>plan-execution 运行完成"]

    classDef intake fill:#e0f2fe,stroke:#0284c7,color:#0c4a6e;
    classDef contract fill:#f8fafc,stroke:#94a3b8,color:#334155;
    classDef research fill:#dcfce7,stroke:#16a34a,color:#14532d;
    classDef runtime fill:#dbeafe,stroke:#2563eb,color:#1e3a8a;
    classDef blocked fill:#fee2e2,stroke:#dc2626,color:#7f1d1d;
    classDef decision fill:#fef3c7,stroke:#a16207,color:#713f12;
    classDef evidence fill:#ede9fe,stroke:#7c3aed,color:#4c1d95;
    class A intake;
    class B contract;
    class D,I research;
    class C,E,F,J runtime;
    class H blocked;
    class G,K decision;
    class L,M evidence;
    subgraph legend["Legend<br/>图例"]
        Z1["🧭 intake / 接入"]
        Z2["🔎 plan / research<br/>规划 / 研究"]
        Z3["⚙️ runtime / 运行时"]
        Z4["🚧 blocked boundary<br/>阻塞边界"]
        Z5["🔁 structured resume<br/>结构化恢复"]
        Z6["✅ completion / 完成"]
    end
    class Z1 intake;
    class Z2 research;
    class Z3 runtime;
    class Z4 blocked;
    class Z5 runtime;
    class Z6 evidence;
```

## Runtime 检查

> 两个渠道都发布 8 个 `Techne.Loom.Runtime.Rust.<rid>` 新会话包、8 个 `Techne.Loom.Runtime.<rid>` 旧会话兼容包和 1 个 `Techne.Loom.Abstractions` SDK，版本一致。 请从[稳定版](../../../packages.released.zh-CN.md)或 [beta](../../../packages.beta.zh-CN.md) 索引选择对应 RID 的精确版本。

- 根据操作系统、CPU 架构和 Linux libc 检测唯一 RID，只获取该 RID 对应的精确 `Techne.Loom.Runtime.Rust.<rid>` 发布包；agent 操作通过 `loom agent` 路由。
- 解压前校验 package identity、版本、SHA-512、nuspec、manifest、ZIP 安全、apphost 和英文 guide 文件。
- Windows 先运行 `loom.exe --guide`，Unix 先运行 `loom --guide`。确认返回版本正确且 guide 路径位于文档根目录内并可读取。
- 后续 schema/demo、compile、prompt-plan、prompt-replan、run 和 resume 都使用同一个已解压 apphost。
- External WorkflowInstance、runtime state、event log 和 audit 输出放在 skill 目录之外。
- 不需要安装 .NET host、DLL 模式或 resolver descriptor，也不支持跨模式 fallback。
- Workflow 自有 schema 和 control metadata 使用英文；用户和业务 payload 可保留来源语言。

## CLI 速查

```powershell
.\loom.exe --guide
.\loom.exe agent compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>
.\loom.exe agent run --workflow-file <external-workflow.json> --context-file <context.json> --audit-output <external-audit-root>
.\loom.exe agent resume --workflow-file <external-workflow.json> --result-file <result.json>
```

Unix 第一条命令使用 `./loom --guide`；其余命令通过 `./loom agent` 前缀调用。`compile`、`prompt-plan` 和 `prompt-replan` 用于准备或校验；只有 `run` 与 `resume` 是 AO 的正式 skill run。
## Blocked 返回

读取结构化 blocked payload，保留 `session_id`、`workflow_file`、`workflow_instance_file`、`event_log_file`、`current_node_id` 和最新 transition 数据。第一次创建图时使用 `prompt-plan`；只有后续 frontier 或 `tbr` 路径需要重设计时才使用 `prompt-replan`。恢复时传入 `transition_id`、可选的 `correlation_key` 和结构化 `payload`。

## 继续阅读

- [AO Guide Hub](ao-guide.md)
- [AO Guide 完整参考](ao-guide-reference.md)
- [Workflow Schema](../reference/workflow-schema.md)
- [Workflow 术语](../../en/architecture/workflow-terminology.md)
