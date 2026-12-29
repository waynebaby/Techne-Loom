# Loom 可执行文件共同输出基线

本页记录 `feature/rust-runtime` 的候选契约。历史 Rust `0.5.14-beta` 在等待时曾以退出码 0 返回内部工作流状态。历史 .NET 的 AO 和 SO 在时间戳、步骤名和状态查询退出码上也有差异。消费者按下表判定当前两个实现。

| 命令或场景 | .NET 与 Rust 的共同要求 | 对调用方的价值 |
|---|---|---|
| `agent` 和 `skill` 工作流消息 | 一条消息三行，分别是模块起始标签、单行 JSON、闭合标签。AO 用 `ao_property`，SO 用 `so_property`。外层键依次为 `type`、`timestampUtc`、`payload` | 同一解析器识别模块和消息边界 |
| `--version` 和 `--guide` | 两端均报告实际实现和包版本。版本回执给出 Lua 版本和 ABI 契约，指南回执给出已安装的文档和构建模板路径 | 运行前即可核对包的身份和版本 |
| `compile` 成功 | 退出 0，单个 JSON 回执，含 `status`、`workflow_json_file`、`workflow_json_bytes`、`compile_audit_path`。验证目录提示单独写到 stderr | 可核验备份和大小 |
| `run` 或 `resume` 等待 | 退出 3，最后一条为 `boundary`，`status=blocked`，`current_step_kind` 使用 PascalCase | 交回执行权，不把等待当成结束 |
| 查询已有工作流 | `status` 成功读取就退出 0，按 `payload.status` 区分 `active`、`blocked`、`completed`、`failed`。AO 按状态返回进度、边界、结果或错误，SO 返回 `status` 摘要 | 即使工作流已经失败，查询本身仍可成功 |
| 文件位置 | 相对输入解析为绝对工作流路径，事件文件位于同一位置并追加 `.events.jsonl`。查询及输入校验失败保留工作流内容 | 切换工作目录后仍能定位同一文件 |
| 恢复标识 | 普通单条串行等待可以省略 `wait_id`。并行等待和 `execution_error` 必须携带当前尝试的标识。显式过期标识被拒绝 | 保留串行调用兼容性，防止错配并行结果 |
| 正常结束 | 退出 0。AO 输出 `result`，SO 先发完成进度再发 `result`。SO 的自动条件可以在最终消息之前产生多条 active 进度 | 消费者要读取完整输出 |
| CLI 输入失败 | 退出 2，`error` 保留可读消息，另给 `diagnostic`，依次提供 `code`、`field`、`expected`、`actual`。无可用值时显式给出 null | 调用方按稳定字段修复输入 |
| 显式投影 | `resumeOutputKey` 是回传键，`outputPath` 和显式绑定决定落点。门禁证据留在 `gate_evaluation`，不自动写入业务字段 `gate_outputs_present` | 同一 `result` 可在不同步骤承载对象和字符串，业务字段无需声明临时键 |
| 旧版兼容 | Rust 仅在明确传入 `--output-format rust-v1` 时使用旧协议。旧日志与已发布包保持原样 | 可以显式过渡到共同协议 |

## 诊断约定

| code | field | expected | actual |
|---|---|---|---|
| FILE_NOT_FOUND | 文件选项 | existing file | missing |
| CONTEXT_TYPE_MISMATCH | 目标字段路径 | 声明的类型 | 实际 JSON 类型，显式空值为字符串 `null` |
| MISSING_REQUIRED_INPUT | 第一项缺失输入 | present | missing |
| RUNTIME_OWNED_FIELD | 受保护的字段 | runtime | external |
| WAIT_ID_MISMATCH | wait_id | null | null |
| TRANSITION_NOT_PENDING | transition_id | null | null |
| COMPILE_FAILED 或 COMMAND_FAILED | null | null | null |

## 实测范围

- [安装包对照](compare_installed_cli.py) 逐模块测试未启动、运行中和无可恢复历史的失败实例，另检查缺失的工作流、上下文、回传结果和离线提交文件。单独核对包版本、实现和已安装文档。
- [双进程比较器](compare_workflows.py) 对比 AO、SO 的编译、推进、查询、过期回传、重放、并发等待及取消。退出码、消息顺序、有效载荷键顺序、字段类型和空值均参与校验。路径、UTC 时间和动态身份先核验，再归一化。同一操作重放的 stdout 要逐字节相同。
- [字幕交接样本](compare_subtitle.py) 源于 SubtitleExtractslator 在 `a6800a85038ec76700c37249188cc4a318ab276a` 的旧执行记录。原始记录只有 Rust beta 一侧。测试使用脱敏输入、临时工作目录和等价的两种表达式，覆盖八次正常回传、连续自动推进、错误类型、不可为空的对象收到 null、缺少 run_id 和越权写入。使用已提供的翻译结果，不访问翻译服务。
- [治理交接样本](compare_enhancement.py) 复现历史六次回传及第七个共享审阅上下文边界。配对图精简了无关分支。原生测试另从仓库现有 Lua 模板启动。
- Linux x64 运行更长的配对流程。MCP 协议、工作流落盘和审计内容分别验证。
- 实现身份、版本、安装目录、Lua 和 C# 的源码文本、构建模板的文件扩展名有意保留。不同语言的消费者表达式必须指向实际运行的代码。JSON 内部对象的键顺序、等价转义和时间精度不承诺逐字节一致。完整的 Ask 会话、所有错误分支、每个 RID 上所有业务场景仍须逐项取证。

## 历史字幕流程复测记录

原始执行记录只有 Rust beta 一侧。本轮在隔离目录重放了 146 个节点的实际工作流。先用源码构建的 Linux x64 可执行文件交叉验证，再从同一提交 `89c60f60` 分别构建并解包 .NET 和 Rust 本地测试包，两者使用同一测试版本 `0.5.15-beta`。下表是本地同版本安装包的回放结果。该版本号仅用于隔离测试，没有替换已发布的包、改动字幕仓库或更新发布锁。[候选 CI](https://github.com/waynebaby/Techne-Loom/actions/runs/52428515363) 独立解析版本 `0.5.16-beta`，在 Linux x64 上运行脱敏交接用例。

补齐旧样本的工作流文件名前缀、字段描述、外部输出归属、调用方 run_id 和 Lua 能力声明。按原始 C# 谓词和等价 Lua 条件运行。保留原有的临时 `result` 回传键，没有为它或 `gate_outputs_present` 增加持久化字段。

| 操作 | 两端退出码 | 两端消息顺序 |
|---|---|---|
| 初次启动 | 3 | boundary |
| 错误类型 | 2 | error |
| 回传 1、2、4、6 | 每次 3 | boundary |
| 回传 3 | 3 | progress × 4 → boundary |
| 回传 5、7 | 每次 3 | progress → boundary |
| 回传 8 | 0 | progress → result |

两端在编译成功后各执行 10 次调用，收到 8 条 `boundary`、7 条 `progress`、1 条 `error` 和 1 条 `result`。按操作核对退出码、消息顺序、载荷键顺序、字段类型及结果。审计文件按各自清单检查路径、内容和摘要。排除已核验的时间、目录等运行期差异后，剩余 22 处差异均为 `consumer_expressions[].source` 中的 C# 或 Lua 源码。最终结果、交接字段和门禁投影相符。
