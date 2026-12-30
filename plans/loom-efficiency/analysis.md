# Loom 效率分析 · 从字幕运行历史复核双端基线

[实施计划](../loom-efficiency-plan.md) · [测量口径与复算步骤](measurement.md) · [上一版分析](https://github.com/waynebaby/Techne-Loom/blob/a995b345a016aed46053ef5e587bc9c207988dbe/plans/loom-efficiency/analysis.md)

**原计划的目标仍成立，首批工作需要重排。** 在这条字幕路径上，Rust 和 .NET 都已经推进到下一个外部等待。值得先查的是宿主如何从一次返回准备下一次提交、有哪些控制信息真的交给了模型，以及错误回传能否在本地提前识别。没有证据支持把减少自动条件次数、合并顺序回传或消除额外 `status` 设为首批收益。

## 1. 三份记录分别回答什么问题

| 证据 | 能核实的事实 | 不能据此推断 |
|---|---|---|
| [SubtitleExtractslator 固定版本](https://github.com/waynebaby/SubtitleExtractslator/tree/a6800a85038ec76700c37249188cc4a318ab276a/.github/skills/subtitle-extractslator) 的隔离运行，Rust `0.5.14-beta` | 当时的驱动、`run.json`、事件、摘要及校验记录。独立工具先提取两条字幕，SO 从单个 SRT 开始，目标中文，固定译文，不封装回视频。146 个节点中只走了一条路径 | 没有同期 .NET 记录，也没有真实翻译调用、模型用量或生产延迟 |
| [双端完整图复测](../rust-runtime/cli-parity.md#历史字幕流程复测记录)，运行时代码 [89c60f60](https://github.com/waynebaby/Techne-Loom/commit/89c60f606cb9610b8e26fd90101b33d50e57bc19) | 146 节点隔离副本补齐归属、字段目录、调用方 `run_id` 和能力声明，使用原 C# 条件与等价 Lua 条件。Linux x64 两端同一测试版本 `0.5.15-beta`。确认每次调用的退出码、帧顺序、字段和终点 | 复测包含输入适配，不能把新旧两次执行的差异直接算成提速，也没有遍历整张图 |
| [同提交 CI 记录](https://github.com/waynebaby/Techne-Loom/actions/runs/52428515363) 的 [脱敏字幕样本](../../tests/rust/subtitle_smoke.py) 和 [双端比较器](../rust-runtime/compare_subtitle.py) | 29 节点，简化条件，保留 8 次回传的类型、次序和 6 次内部推进。可逐帧核对 `subtitle/traces.json`，另有首尾重放及 4 类拒绝 | 只代表这份简化样本。下文的字节数不能代替完整图、真实 stdout 流量或模型输入 |

旧驱动在每轮分派时读取执行副本，从 `activeWaitGroups` 取得当前记录。八次正常回传对应八次取待办的本地读取，另有终态和断言读取。没有额外的正常路径 `status` 调用。双端回放驱动也在提交前读取当前副本。驱动脚本内的文件读取、Loom 进程调用、宿主工具往返和模型请求要分别计数。

## 2. 逐次还原一次成功任务

起点为编译成功后的 `loom skill run`，返回首个 `boundary`，退出码 3。下表按回传顺序列出原图的步骤与新基线的成功输出。字段列表示临时 `result` 投影到的业务字段。条件名取自原图，CI 小样保留条件数量和位置。

| 次序 | 提交时的等待 | 目标字段和类型 | 本次调用内部完成的判断 | 该次 `resume` 的输出和下一个停止点 |
|---|---|---|---|---|
| 1 | `normalize_request` | `normalized_request` 对象 | 无 | `boundary` 等待 `ensure_cli_runtime` |
| 2 | `ensure_cli_runtime` | `runtime_host` 对象 | 无 | `boundary` 等待 `read_localpaths` |
| 3 | `read_localpaths` | `localpaths_memory` 对象 | `execution_profile_ready`、`route_single_request`、`route_cli_mode`、`single_is_srt` | 4 条 `progress` 后返回 `boundary`，等待 `group_translation_input` |
| 4 | `group_translation_input` | `translation_groups` 对象 | 无 | `boundary` 等待 `update_translation_memory` |
| 5 | `update_translation_memory` | `translation_memory` 对象 | `translate_via_model` | 1 条 `progress` 后返回 `boundary`，等待 `model_translate` |
| 6 | `model_translate` | `translated_groups` 对象 | 无 | `boundary` 等待 `merge_translation` |
| 7 | `merge_translation` | `final_subtitle_path` 字符串 | `skip_mux_output` | 1 条 `progress` 后返回 `boundary`，等待 `emit_single_summary` |
| 8 | `emit_single_summary` | `run_summary_path` 字符串 | 无 | `progress(completed)` 后返回 `result`，退出码 0 |

- **运行时已经自动推进。** 旧实例有 22 条历史，分为 8 条等待、8 条外部回传完成和 6 条条件通过。一次启动加八次有效恢复形成 9 条操作账本记录和 9 个执行事件。新基线每端正常路径同样只需 9 次调用，输出 8 条等待、6 条活动进度、1 条完成进度和 1 条结果，共 16 帧。第 3 次回传产生 5 帧，宿主只需处理 1 次新等待。
- **失败要单列。** 完整图另在首次等待主动提交错误布尔值，收到 `error` 及退出码 2。计入这次探测后每端为 10 次调用、17 帧。拒绝没有增加一次成功提交，不能由此推算真实返工率。双端比较剩下的 22 处表达式源码差异来自 `consumer_expressions[].source` 的语言差别，与旧实例 22 条历史无关。
- **业务职责仍有先后依赖。** 7 项为 `SubagentCall`，只有 `model_translate` 为 `ModelThink`。旧驱动使用预置结果，例如第二步检查字幕工具的帮助，第三步取本地说明的摘要，第六步返回固定译文。节点种类无法证明模型调用次数。可以让授权宿主承担取等待、组装载荷和检查类型的机械工作，角色判断、证据生成、业务写入及人工授权仍由相应责任方完成。

## 3. 新基线还差什么

| 宿主问题 | 两端 SO CLI 实际返回 | 对效率计划的影响 |
|---|---|---|
| 当前需要什么 | 小样两端各 8/8 条 `boundary` 带 `skill_hint`、`memory_for_next_step`、`required_inputs`、`projection_contract`、`context_fields`。字段存在也可能内容为空 | 直接复用。宿主只对缺失或冲突部分补读，保留原始帧供核查 |
| 应提交给谁 | 两端各 0/8 条边界在 `payload` 顶层带 `pending_transition_id`、`transition_id`、`wait_id` 或 `active_wait_groups` | 由宿主在原执行副本上核对有效等待。`current_node_id` 标识节点，`gate_evaluation.transitionId` 指向已评估的转换，第 3 次回传后它指向最后一个自动条件。两者都不能当作下一次提交 ID |
| 如何构造有效结果 | 前六步为证据对象，后两步为路径字符串。第一步还要求 `run_id`、`input_extension`、`mux_requested` | 依 `resume_output_key`、`output_path` 和绑定查找对应的 `context_fields[].path`，不能默认取第一项。`result=false` 在第一步违反对象约束，`mux_requested=false` 则是合法值。缺失、空值与假值分别检查 |
| 一次返回何时需要模型 | 同一次调用可连续出现进度和边界，审计交付说明也会随帧出现 | 宿主保留并展示必要进度与文件，识别真正需要决策的等待。逐帧转发给模型是否发生仍需观测 |

对照实现见 [.NET SO](../../src/dotnet/Techne.Loom.SkillOrchestrator/Program.cs) 和 [Rust CLI](../../src/rust/script-engine/src/bin/loom/cli.rs)。这条结论限于 SO CLI 的这组样本。[.NET MCP](../../src/dotnet/Techne.Loom.Common/Mcp/WorkflowMcpToolSet.cs) 与 [Rust MCP](../../src/rust/script-engine/src/bin/loom/mcp.rs) 的执行结果已有 `pending_transition_id` 和 `pending_step_kind`，其字段集合与 SO CLI 有别。AO 和 MCP 各自取证后再排期。

## 4. 哪些优化已有量级依据

### 模型可能收到的控制信息

对同一份 CI 正常轨迹做一次只读计算。完整保留原始响应和审计交付，在一份假想的模型输入副本中仅将 `payload.audit_artifacts` 缩成 `workflow_id`、`action` 和 `sequence`。其他字段原样保留，包括 `must_show_to_user_files`、位置提示、门禁、类型、角色提示及所有进度帧。按[相同的 UTF-8 口径](measurement.md#2-复算历史样本)计数，两端各自得到下表。

| 每端同一次成功路径 | 原归一化帧 | 假想视图 | 相差 |
|---|---:|---:|---:|
| 全部 16 帧 | 45,063 B | 22,887 B | 22,176 B，49.21% |
| 其中 8 条等待 | 27,616 B | 16,528 B | 11,088 B，40.15% |

这是**可供筛选的字节量**。如果宿主本来只把等待交给模型，应关注第二行。如果宿主已自行处理审计数据，这个变化可能没有增益。两行有包含关系。还要计入证据补读和错误处理，才能报告真实模型用量或耗时变化。审计失败、需要审批、用户要求详情或缺少证据时，优先交付完整必要信息。

### 留存文件中的重复内容

同一 CI 成功用例的 `valid/audit/` 下，.NET 有 80 个非空文件共 1,019,076 B，Rust 有 89 个共 1,730,785 B。每端各有 16 份 `workflow.analysis.json`、16 份 `workflow.dataflow.json`，按实现和文件名分别比较，每组只有一种文件内容。相反，16 份 `workflow.json` 在每端都有 15 种内容。优先测重复分析与数据流文件的生成、复制和同步耗时，保留各步的实例快照及审计引用。

两个实现的账本布局不同。.NET 的 `run.json` 加 `run.json.operations.jsonl` 为 28,076 + 115,961 B，Rust 的 `run.json` 含内嵌账本，为 145,925 B。归档文件大小不反映写入次数、临时文件或同步耗时。以上证据支持提前做 R7.1 分项测量，尚不足以选择存储方案或判断哪端更快。

## 5. 对原计划的判断

**字幕路径优先做 R1 和收窄后的 R2。** 查明宿主实际送给模型的内容，分别验证只读视图和回传预检。R7.1 先测重复文件的成本，R4 等观测到说明被重复注入再启动。独立分组、MCP、Lua 编写、Skill 迁移和发布都需要自己的样本。随后按维护需求提前实施了 [R8 Rust 共享核心](rust-core.md)，工作流状态映射已由 Rust 维护。详见[逐项处置及启动条件](../loom-efficiency-plan.md#2-原计划逐项处置)。
