# Loom 效率分析与证据

[返回实施计划](../loom-efficiency-plan.md) · [查看度量与验收方法](measurement.md)

分析基线为 [development 快照 0af431ac](https://github.com/waynebaby/Techne-Loom/tree/0af431ac6c545240990114fd673df6ac15335e55)。发布二进制来自 `664e8ef6`，随后机器人在 `0af431ac` 同步文档和 Skill 版本。本文区分代码事实、单次观测与待测假设。文中的接口草案均未发布。

## 1. 先优化哪一步

当用户要求 Agent 处理一份字幕时，值得测的是从收到请求到拿到正确字幕，模型读了多少无关材料、宿主来回调用了多少次、失败后重做了多少工作。单次表达式执行耗时只解释其中一部分。

| 顺序 | 决策依据 | 先做的实验 | 什么结果会改变优先级 |
|---|---|---|---|
| 1 | 两个 Skill 的入口和模板都很大，调用端已有摘要和局部查询 | 追踪首次有效等待前的实际读取，再对照精简入口与等待摘要 | 如果开销主要来自宿主反复注入同一文档，先修宿主缓存与装载策略 |
| 2 | 有显式宿主步骤、可并行等待和人工决策，三者成本不同 | 区分必要的业务交互、探查状态和重复提交 | 若往返主要是前后依赖或人类回答，保留逐步交互，不开发批量写入 |
| 3 | 脚本已有 Build/Edit/Verify，生成物仍需覆盖契约和绑定 | 以相同变更任务衡量手写与 Lua 组合函数的净输入及修复次数 | 若提示、示例和排错抵消节省，保留少量函数，暂缓新语法 |
| 4 | 当前持久化会重复序列化部分已提交内容 | 分开统计实例、事件投影、审计、业务文件写入量 | 若主要成本来自业务数据，先做引用管理，暂缓存储格式变更 |
| 并行 | 发布耗时有明确的串行段，且曾出现部分发布 | 前移独立测试、复用候选包验证、演练中断恢复 | 若墙钟缩短但 runner 用量暴涨，优先调整依赖和缓存 |

产品侧用每个成功业务任务的模型开销、等待次数与端到端时延衡量。工程侧单列编写、迁移、构建及发布成本。不能用包变小推算 Token 节省，也不能用跳过失败任务提高吞吐量。

## 2. 哪些数字已经有证据

### 2.1 安装与冷启动

[0.5.14-beta 发布记录](https://github.com/waynebaby/Techne-Loom/releases/tag/nuget-beta-latest) 对应 8 个 Rust RID、8 个 .NET RID 和一个无 RID 的 Abstractions SDK。该 GitHub 标签会滚动更新，复核历史大小时使用锁定版本的 NuGet 包。下列数值为发布时 NuGet 的压缩包字节数，不含解压、校验和首次执行。

| RID | Rust 包字节数 |
|---|---:|
| win-x64 | 755,773 |
| win-arm64 | 711,005 |
| linux-x64 | 942,864 |
| linux-arm64 | 917,847 |
| linux-musl-x64 | 1,043,748 |
| linux-musl-arm64 | 1,015,305 |
| osx-x64 | 885,534 |
| osx-arm64 | 842,029 |

同一版本的 [linux-x64 Rust 包](https://www.nuget.org/packages/Techne.Loom.Runtime.Rust.linux-x64/0.5.14-beta) 为 942,864 B，[.NET 包](https://www.nuget.org/packages/Techne.Loom.Runtime.linux-x64/0.5.14-beta) 为 38,704,484 B。仅比较下载量，减少约 97.6%。[解析器](../../scripts/ResolveLoomRuntime.py) 和 [安装器](../../scripts/InstallRuntimeCandidate.py) 在缓存命中后仍会进行完整性检查。后续应分开计时版本选择、下载、包校验、解压、文件核验、启动进程和读取指南。在同一业务任务内复用已验证的选择结果时，仍须识别文件被替换、版本变化和绑定变化。

### 2.2 内置 Skill 的静态体量

以下是此提交检出的 UTF-8 文件字节数。节点数按各自模板顶层 `nodes` 的键计数。两个 Skill 的自举模板都由 SO 持有，计划执行 Skill 的后续 AO 业务流程另计。

| Skill | SKILL.md | Lua 模板 | C# 模板 | 各模板节点数 |
|---|---:|---:|---:|---:|
| [loom-plan-execution](../../.agents/skills/loom-plan-execution/SKILL.md) | 25,026 | 90,601 | 91,678 | 51 |
| [loom-skill-enhancement](../../.agents/skills/loom-skill-enhancement/SKILL.md) | 32,467 | 188,968 | 191,510 | 74 |

两个版本模板的字节数接近。改写作者使用的语言只解决一部分问题。应让运行时处理完整 JSON，让 Agent 只读当前任务的必要内容。入口已有按阶段引用的文件，首先记录哪些段落被强制加载或重复读取。统计宿主交给模型的实际文本，单独列出解析器内部读取的字节。两者不可相加为 Token。

[StartLoomSkill.py](../../scripts/StartLoomSkill.py) 已经可以为两项内置 Skill 选择版本、装载匹配模板、生成外部副本并执行首次编译和运行。可以沿用这一入口做计时。启动成功不能证明所有业务分支都可达，尤其要分开核对运行已有模板与设计新工作流所需的指南、契约索引和脚本参考。

### 2.3 字幕隔离案例

来源为 [SubtitleExtractslator 固定版本](https://github.com/waynebaby/SubtitleExtractslator/tree/a6800a85038ec76700c37249188cc4a318ab276a/.github/skills/subtitle-extractslator)。当时的模板与说明指向 `0.3.328`，锁文件仍使用旧包名 `Techne.Loom.SkillOrchestrator` 和 `0.5.13`。样例证明只改锁文件会留下迁移风险。

- 历史实验用独立字幕 CLI 提取两条英文字幕，再把 SRT 交给隔离副本。用从 NuGet 验证安装的 Rust SO `0.5.14-beta` 编译并运行。译文由测试预置，时间码保持一致。
- 该图有 146 个节点。一次成功路径包括归一化请求、确认 CLI、读取本地路径说明、分组、更新术语记忆、提供译文、合并、生成摘要，共 8 次外部结果提交。最终有 22 条历史、9 条执行事件和 9 个操作账本项。三种计数含义不同。
- 错误类型的首次恢复被拒绝，原文件保持不变。增强流程的检查只到 `build_shared_review_context`。测试未验证所有分支、真实翻译 API、全自动迁移或完整人工审批。
- 临时适配包含表达式改写和宿主步骤映射。不能把字符串替换或把 `askUser` 改为普通等待当作通用迁移规则。应单独证明缺失值、空值、条件短路、凭据与用户授权语义。
- 这是一条既有观测。仓库不收录外部 Skill 源码、实际字幕、用户配置、运行目录或查询凭据。常规 CI 使用自有等价小样，外部样本仅在获准的隔离环境复测。正式版发布前不更新字幕仓库。

**可验证的改进**是让宿主直接从返回值取得下一项工作所需的字段，减少额外的状态查询。8 个操作有先后依赖，不能假定一次批处理就能替代。测批处理应另用可独立领取的字幕组，合并时仍按原时间顺序。

## 3. 当前运行时和优化边界

| 领域 | 代码中的现状 | 需要验证的变化 |
|---|---|---|
| 确定性推进 | Rust [advance](../../src/rust/script-engine/src/bin/loom/workflow.rs) 已有等待、恢复、超时、取消及有界循环。.NET [RunUntilBoundaryAsync](../../src/dotnet/Techne.Loom.Common/TaskTracking/Runtime/WorkflowExecutionCore.cs) 也推进到边界 | 分析现有停止原因。保留循环预算、真外部步骤和人工决定。优先补齐下一项任务的上下文 |
| CLI | Rust [run](../../src/rust/script-engine/src/bin/loom/main.rs) 返回状态、当前节点、活动等待组和工作流路径，特定路径还会返回 Ask 信息 | 对照当前返回与宿主下一次读取，按需加入类型、输入引用、证据要求和精简操作提示。避免再次复制完整等待组 |
| MCP | Rust [stdio 服务](../../src/rust/script-engine/src/bin/loom/mcp.rs) 与 [.NET 工具集](../../src/dotnet/Techne.Loom.Common/Mcp/WorkflowMcpToolSet.cs) 有状态、片段、事件及制品查询。Rust 局部查询会读取并校验实例，再限制响应大小 | 分开测进程启动、初始化、工具往返和服务端解析。连接可复用，工作流必须能在断连后从磁盘恢复 |
| Lua 与 C# | [Rust 指南](../../src/rust/loom-guide.md) 已定义 Lua 5.4 Build/Edit/Verify。[.NET Lua 宿主](../../src/dotnet/Techne.Loom.Common/TaskTracking/Runtime/LuaWorkflowScriptHost.cs) 通过 [原生接口](../../src/dotnet/Techne.Loom.Common/TaskTracking/Runtime/LuaScriptEngineNative.cs) 使用共享引擎。C# 仍走 Roslyn | 先验证组合函数能否降低重复样板和修复次数。两套编排实现仍独立，脚本引擎复用不代表工作流可以跨运行时恢复 |
| 持久化 | Rust 主文件含 history、operationLedger 和 executionEvents。[事件投影](../../src/rust/script-engine/src/bin/loom/events.rs) 会重新输出所有执行事件。.NET [文件执行服务](../../src/dotnet/Techne.Loom.Common/TaskTracking/Runtime/WorkflowFileExecutionService.cs) 使用不同的文件和日志路径 | 先按实现测写入构成。保持一个权威实例，优先试验可重建投影和外部业务制品，谨慎评估主文件格式变化 |
| 迁移 | 已有[迁移手册](../../.agents/skills/loom-skill-enhancement/reference/migration-script-playbook.md)和[语义探测案例](../../.agents/skills/loom-skill-enhancement/reference/runtime-semantic-migration.md)，历史版本结论有适用范围 | 以当前精确版本重跑语义探测，输出可自动处理、需人工处理及不支持项。源实例和历史会话保持原绑定 |

### 3.1 写入成本的可检验估算

若每次提交新增一条大小相近的执行事件，连续 N 次全量投影会序列化 N × (N + 1) / 2 条记录。100 次提交对应 5,050 条记录的序列化工作。这个估算仅覆盖投影，不能据此声称总 I/O 能降低 98%。主文件、审计文件、重试重建与文件系统同步需要单独计量。

先评估减少重复内联的大结果、复用已验证制品和校验投影前缀。若投影本身只占总写入 5%，即使完全消除该项也达不到总写入下降 80% 的假设。此时应记录上限，重新选择试验对象。

### 3.2 安全与一致性成本

压缩上下文不能移除 `context_fields` 类型、用户拥有的字段、审批依据、等待身份、错误原因或证据引用。旧结果重投必须走原有幂等路径，不能重放外部副作用。Ask 的人类回执只回答对应问题，不能替代其他授权。任何提升若伴随首次成功率下降、重复写入、审计缺失或错误绑定，都应先撤回，再讨论性能。

## 4. CI 的时间花在哪里

[发布运行 52360272139](https://github.com/waynebaby/Techne-Loom/actions/runs/52360272139) 的 22 项任务通过。[独立 Rust CI](https://github.com/waynebaby/Techne-Loom/actions/runs/52360272124) 的 11 项也通过。下表根据发布运行的 GitHub 时间戳计算，取 UTC，含任务之间等待。并行任务不重复相加。

| 区间 | 开始至结束 | 用时 |
|---|---|---:|
| 触发、版本解析、矩阵、17 包汇总，直到发布任务开始 | 18:40:01–18:46:54 | 6 分 53 秒 |
| 发布任务准备和构建 | 18:46:54–18:48:10 | 1 分 16 秒 |
| 完整 .NET 测试 | 18:48:10–18:54:08 | 5 分 58 秒 |
| 下载、校验、准备、登录，直到推送开始 | 18:54:08–18:54:38 | 30 秒 |
| NuGet 推送 | 18:54:38–18:55:24 | 46 秒 |
| NuGet 逐包可见性检查 | 18:55:24–19:04:29 | 9 分 05 秒 |
| GitHub 资产、文档、锁和收尾 | 19:04:29–19:05:03 | 34 秒 |

总计 25 分 02 秒，扣除可见性检查为 15 分 57 秒。首个推送前经过 14 分 37 秒。一次成功运行只能定位候选瓶颈。该次重试还涉及一个已存在的 SDK，不能当成全新版本发布的典型值。

1. [发布工作流](../../.github/workflows/publish-development.yml) 的完整测试在矩阵结束后开始。把无发布权限的完整测试前移，与矩阵独立运行，有机会缩短关键路径。必须测量 runner 排队和资源竞争后才能确认节省。
2. [可复用工作流](../../.github/workflows/rust-runtime-ci.yml) 的每个 RID 任务同时生成原生 Rust 和带 Lua 引擎的 .NET 候选包，linux-x64 还生成 SDK。外层 .NET、SDK 任务另有兼容检查和外部消费者验证。两类产物配置不同。先逐检查项映射，再把真正等价的检查移到发布候选上，保留独有的兼容验证、对称任务名及统一报告。
3. 以前的[校验失败](https://github.com/waynebaby/Techne-Loom/actions/runs/52352672310)暴露了 .NET 包的 Lua 元数据兼容问题。[部分推送](https://github.com/waynebaby/Techne-Loom/actions/runs/52357340770)中 SDK 已被接收，Rust 许可证 URL 被拒。现有版本修复了这两项。后续要验证所有包的元数据、来源和恢复流程，避免将重复上传提示当成内容一致的证明。
4. NuGet 可见性是外部耗时。可以改进进度报告和断点续验，仍须等所有精确 ID 和版本可下载，才刷新发行说明、索引和 Skill 锁。
