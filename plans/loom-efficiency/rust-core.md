# R8 · 共用 Rust 工作流输出规则

[效率计划](../loom-efficiency-plan.md) · [字幕运行证据](analysis.md) · [原生接口](../../src/rust/ABI-v1.md#workflow-output-catalog)

**决定采用 Rust 核心，先统一工作流状态的公开表示。** 以 [feature/rust-runtime 的 219b4cfd](https://github.com/waynebaby/Techne-Loom/commit/219b4cfd964ed3948e67587bcd8e5bda9287b3c6) 为双端基线，以同一版本 .NET 宿主的外部行为为参照。在 `plan/loom-efficiency` 实施。保留宿主的执行、验证、存储和授权边界。

## 1. 为什么先做这一块

对 `git log --first-parent b4f4e0f6^..219b4cfd` 中每个提交，用 `git show --format= --name-only <commit>` 统计 `src/dotnet/` 的 C# 文件和 `src/rust/` 的 Rust 文件。同一文件跨提交分别计数。

| 提交 | C# 文件 | Rust 文件 | 相关改动 |
|---|---:|---:|---|
| `b4f4e0f6` | 14 | 8 | CLI 交接、结构化诊断、上下文类型和门禁投影 |
| `35b6bbe4` | 3 | 3 | 身份、路径和类型失败证据 |
| `89c60f60` | 3 | 4 | 查询输出、失败、串行恢复和退出码 |
| `219b4cfd` | 0 | 0 | 复测记录 |

这个专门做双端对齐的窗口中，3 次代码提交都需要两端配合。状态查询与交接、类型校验、失败说明有共同改动。没有足够记录可把脚本编写、持久化或 MCP 缺陷分别算作双改工时。提交没有维护时长，不能据此推算节约百分比。选中状态投影还有一个直接原因，AO、SO、MCP 原先各自维护相似的映射，字幕路径同时用到了等待、完成和错误。

## 2. 三种维护方式的取舍

| 方案 | 下次更改同一条映射 | 限制和决定 |
|---|---|---|
| 两端分别实现 | 修改 Rust、C# 各入口并同步测试 | 基线做法，漏改只能在后续对照发现 |
| 共用行为样本 | 修改共同样本，仍需分别改实现 | 保留为行为验收，无法消除重复实现 |
| Rust 实现，宿主消费其结果 | 只在 [workflow_output.rs](../../src/rust/script-engine/src/workflow_output.rs) 改生产规则，重新生成独立构建所需的快照 | 本次采用。Rust 直接投影，双端构建的 .NET 通过同一原生库读取 Rust 计算出的全部状态行，每进程缓存一次 |

| 状态 | CLI | MCP | AO 消息 | AO 执行退出码 | SO 执行退出码 |
|---|---|---|---|---:|---:|
| `drafting`、`readyToStart`、`running` | `active` | `running` | `progress` | 0 | 3 |
| `waitingExternal` | `blocked` | `blocked` | `boundary` | 3 | 3 |
| `failed` | `failed` | `failed` | `error` | 2 | 2 |
| `succeeded` | `completed` | `completed` | `result` | 0 | 0 |

成功查询 `status` 总是退出 0，包括查询到失败的实例。SO 的中间进度和多帧顺序仍由宿主处理。SO 在未到终点且无失败时的执行退出码按 .NET 规则为 3。Rust 另有无可选转换的 `blocked`，沿用等待的展示值，不能凭展示值授权恢复。SO 的失败重试仍需核实失败历史和转换归属。未把 .NET 的可恢复失败路径泛化为所有 Rust 失败都可重试。

## 3. 边界、代价和回退

- **原生构建。** `LoomLuaEngine` 已由双端候选构建提供。`loom_workflow_output_catalog_v1` 通过现有共享库返回 586 B 的 UTF-8 数据，.NET 提供 4,096 B 缓冲区，只复制实际长度。调用不传工作流、字幕或业务上下文，不创建 Lua 状态。Rust 无跨调用指针，调用方拥有缓冲区。固定六行计算无异步工作，也没有需要取消的挂起任务。
- **错误处理。** 接口检查 ABI 版本及所需长度，短缓冲区不写部分结果，Rust panic 转为状态码。双端构建在处理工作流前加载并校验完整目录，库缺失、缺少接口或数据不匹配会报错。不能静默切换到其它实现。Linux 隔离检查分别移除库、换入旧库，`skill run` 均返回错误帧及退出码 2，执行副本字节不变。
- **独立 .NET 构建。** 未设置 `LoomLuaEngine` 时，构建嵌入 Rust 导出的 [workflow-output.v1.json](../../src/rust/script-engine/workflow-output.v1.json)。从 `src/rust` 运行 `cargo run --locked --example export_workflow_output` 可重建快照。`cargo test --workspace --locked` 检查快照与 Rust 结果一致。仅运行 .NET 测试无法发现快照漂移。
- **体积。** 同一 Linux x64 环境的开发 Release 构建中，原生库由 1,409,904 B 变为 1,455,976 B，Rust 可执行文件由 2,791,344 B 变为 2,796,976 B。分别增加 46,072 B 和 5,632 B。数据来自未压缩二进制，不能推导启动耗时或用户下载量。没有增加依赖、包、SDK 接口或第三方许可证。
- **兼容与回退。** 维持 ABI v1 和现有 CLI 帧结构。调用约定或字段形状发生不兼容变化时新增版本入口并保留旧入口，直到旧宿主退出支持范围。回退时将本次宿主接线与核心作为同一提交撤回，成对重建，保留原始工作流、账本及历史测试数据。无需转换运行中的实例。

## 4. 测试归属和证据

规则用例由 Rust 维护。涉及 .NET 专有行为、C# 编译、实际宿主和原生加载的集成断言继续执行。

| 原行为依据 | Rust 侧验收 |
|---|---|
| .NET AO 工作流帧、退出码、SO 生命周期与取消信号 | [Rust 核心用例](../../src/rust/script-engine/src/workflow_output.rs) 和 [CLI / MCP 宿主用例](../../src/rust/script-engine/src/bin/loom/output_tests.rs) 直接覆盖状态、查询、退出码、路径、标志及取消信号 |
| 原生库边界 | [Rust ABI 用例](../../src/rust/script-engine/src/ffi.rs) 检查空指针、申请长度、短缓冲区、完整返回和逐字节一致性 |
| .NET 对已完成实例的 `status` 断言、字幕拒绝后的待办 | [Rust 双端用例](../../src/rust/script-engine/tests/paired_output.rs) 启动两个可执行文件，读取各自的已完成副本和被拒绝后仍等待的副本，检查退出码、身份、状态、恢复标志、路径与原文件未改动 |
| 正常交付、重放和拒绝路径 | [字幕对照](../rust-runtime/compare_subtitle.py) 继续比较九次正常操作、首尾重放与四类拒绝。新增的 Rust 检查在这批独立副本就绪后执行 |

双端用例需要两个可执行文件和真实运行副本。常规 Cargo 测试将其标为需另行运行，[CI](../../.github/workflows/rust-runtime-ci.yml) 在字幕对照成功后显式执行。在 `src/rust` 下指定 `LOOM_DOTNET_APPHOST`、`LOOM_RUST_APPHOST`、`LOOM_SUBTITLE_ARTIFACTS` 三个绝对路径，运行 `cargo test --workspace --locked --test paired_output -- --ignored`。任何输入缺失都会使该步骤失败。

## 5. 验收记录

2026-12-29，代码提交 [60ea2065](https://github.com/waynebaby/Techne-Loom/commit/60ea206571835bb904371e168035136918c89c57)。本次结果用于开发验证。

- Linux x64 本地测试使用 Rust 1.90.0 和 .NET SDK 9.0.321。开发版程序均为 `0.1.0`。Rust 格式、Clippy、63 项常规测试以及另行执行的 1 项双端测试通过。.NET Release 构建成功，保留原有两条 xUnit2012 警告，98 项针对性测试通过。独立 .NET 构建在没有原生库时成功查询了工作流。
- 同一自包含 .NET 程序导出 AO、SO 各自的 schema 和 demo，两份 demo 都编译成功。两端的 MCP 运行和恢复达到 `completed`。字幕对照的 9 次正常操作、重放与 4 类拒绝相符，Rust 双端测试另核实查询前后文件字节一致。
- [Rust Runtime CI](https://github.com/waynebaby/Techne-Loom/actions/runs/52435128049) 的 11 个任务全部成功。常规 Cargo 测试与单独的双端测试均成功。远程 .NET 用例为 SO 89 项、AO 41 项，与本地筛选范围有交集，不相加。8 个 RID 的候选构建和 17 个同版本包的完整性检查通过。候选为 `0.5.16-beta`，本次没有发布。

下表使用 [基线 CI](https://github.com/waynebaby/Techne-Loom/actions/runs/52428515363) 和 [R8 CI](https://github.com/waynebaby/Techne-Loom/actions/runs/52435128049) 的 `candidate-pair-<rid>` 制品元数据 `size_in_bytes`。每行是 GitHub Actions 整份压缩制品，包含该 RID 的 .NET 与 Rust 包及其校验文件，Linux x64 还包含 SDK。构建环境和压缩也会影响差值，不能归为单个包或某一函数的增量。

| RID | 基线 B | R8 B | 增量 B |
|---|---:|---:|---:|
| linux-arm64 | 38,160,654 | 38,179,966 | 19,312 |
| linux-musl-arm64 | 38,266,782 | 38,284,171 | 17,389 |
| linux-musl-x64 | 39,816,183 | 39,828,375 | 12,192 |
| linux-x64 | 39,875,010 | 39,884,646 | 9,636 |
| osx-arm64 | 37,661,692 | 37,675,948 | 14,256 |
| osx-x64 | 39,968,965 | 39,994,497 | 25,532 |
| win-arm64 | 38,173,851 | 38,189,357 | 15,506 |
| win-x64 | 39,446,421 | 39,470,870 | 24,449 |

## 6. R8.5–R8.12 共享规则和回退

`d955fb1a` 和 `da6a529d` 扩展了共享规则。Rust 在 `src/rust/script-engine/src` 下实现纯函数，由 `workflow_policy.rs` 通过 `loom_workflow_policy_catalog_v1` 导出有限规则。原生调用方提供 64 KiB 缓冲区。`.NET` 无原生库的独立构建读取由相同函数生成的 `workflow-policy.v1.json`。更新时在 `src/rust` 运行 `cargo run --locked --example export_workflow_output`，提交快照并运行 Rust 一致性测试。

| 范围 | Rust 维护的规则 | 保留在宿主的工作 |
|---|---|---|
| R8.5–7 | 错误默认值、字段类型和归属、等待投影 | 读取上下文、路由命令、构造展示和 JSON 帧 |
| R8.8–10 | 类型化门禁、汇合结果、推进、过期、重试 | 表达式解析和执行、调度、取消生效和宿主特定扩展 |
| R8.11 | 操作 ID 限制、相同请求的重放判定和不确定状态 | 请求规范化、锁、序列化、写入、历史格式读取 |
| R8.12 | Rust 宿主从权威事件序列校验和修复 JSONL | .NET 原有日志、证据文件、外部事务交互 |

`journal.rs` 拒绝不合法的操作 ID。请求不符时报告冲突，已开始而尚未完成时不得重复执行。Rust 写者从读取实例到持久化派生证据持续持有路径锁，保留原文件锁。派生事件只在已验证的普通单链接文件上追加，校验失败重建。Windows 保留替换写入。部分尾行、错误前缀、重复记录和空文件均有重建测试。没有更换权威格式或合并两个宿主的存储文件。

回退时同时回退原生库、两个入口的适配、导出快照和相关测试，保持部署一致。完整保留工作流、操作记录、角色证据和业务制品。不得删除操作记录来消除不确定状态。事件投影可以退回整份替换。详见[存储实验](storage.md)及[执行台账](execution.md)。
