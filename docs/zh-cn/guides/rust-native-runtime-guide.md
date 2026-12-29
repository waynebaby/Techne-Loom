# 原生 Rust Runtime Guide

[English](../../en/guides/rust-native-runtime-guide.md) | [根目录](../../README.md)

<!-- guide-version:start -->
版本：0.5.14-beta
构建：源码树候选说明；这不能证明 0.5.14-beta package 已发布
<!-- guide-version:end -->



运行包、CLI、stdio MCP 和目标 Skill 均无需安装 Python。仓库的开发测试可以使用 Python。可通过 `loom --capabilities` 的 `requiresPython` 字段确认，直接调用安装好的可执行文件。
当所选 feed 中存在宿主 RID 对应的精确版本 package 时，beta 优先使用原生 Rust runtime。本源码树 guide 描述候选行为；版本号本身不证明 package 已发布。stable release 仍默认使用自包含 .NET runtime。安装精确 package 后，直接检查其 apphost：

```bash
loom --version
loom --capabilities
loom --guide
```

stable package 使用 .NET。beta package 优先匹配的 Rust package；只有权威 feed 确认该 RID 的 Rust package 缺失后，才使用同版本 .NET。网络、完整性、解压、guide 或启动失败都不能作为 fallback 理由。C# builder template 使用 .NET apphost。现有 workflow 继续绑定存储的 runtime identity。操作 package 前请阅读精确 package index 和[平台检测契约](../reference/runtime/platform-detection.md)。
## 启动原生 SO Workflow

`/loom-plan-execution` 和 `/loom-skill-enhancement` 的 beta 版 SO 模板使用 Lua 5.4 和 `rust-so`。单命令启动方式是 `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]`；它按 lock 选择 template 并启动外部 workflow 副本。可以通过 `--context-file` 传入调用方的初始数据。

运行 `/loom-plan-execution` 前，先在 `caller.json` 中保存一个 JSON 对象。在它的 `plan` 子对象中，将 `requested_business_outcome` 字符串设为用户已确认的业务目标。收集治理范围时，运行时会把该值写入 `terminal_business_objective`。缺少目标时，运行时会拒绝这次提交并保留原等待点。

```bash
cp .agents/skills/loom-plan-execution/assets/so-workflow/loom-plan-execution--so-template.lua.json ./loom-plan-execution--trial.json
loom skill compile --workflow-file ./loom-plan-execution--trial.json
loom skill run --workflow-file ./loom-plan-execution--trial.json --context-file ./caller.json
```

运行前只复制一次 checked-in template 到 skill 目录外的新文件，命名为 `<ownerSkillSlug>--<purpose>.json`；本例 owner slug 为 `loom-plan-execution`。使用同一 apphost 编译和运行该副本，之后继续用同一 workflow 文件和 implementation resume。

候选 CLI 使用 `loom agent <command> ...` 或 `loom skill <command> ...`。普通 workflow 响应封装在 `<ao_property>` 或 `<so_property>` 中，包含一个 JSON frame，其中 `type`、`payload` 与外层 `timestampUtc` 均由两个模块使用。`current_step_kind` 使用 PascalCase 值，例如 `WaitResume`。即使 workflow 正在等待，`status` 的退出码也为 0；run/resume 到达外部等待边界时为 3；失败的 workflow 或命令操作为 2。错误 frame 带有 `diagnostic` 对象，包含 `code`、`field`、`expected` 和 `actual` 信息。仅当 legacy consumer 需要时，才添加 `--output-format rust-v1` 请求不带 wrapper 的 Rust JSON；它不改变 runtime 选择或 workflow 语义。


每个 workflow 副本都会保存 implementation 和精确 runtime version。暂停的 workflow 应继续使用该 implementation 与版本；不要用 Rust resume .NET workflow，也不要用 .NET resume Rust workflow。若要使用另一种 implementation，应从相应 template 创建新的 workflow lineage，并保留原 workflow 与 evidence。

两种 implementation 都提供 `loom agent` 和 `loom skill`；独立提问使用 `loom ask`。Rust CLI 仍是 beta implementation，描述其 evidence 时应限定到已测试的功能与平台。命令名称相同本身不代表行为已经完全一致。

## 原生命令与工作流迁移

提问、进度简报和总结优先使用用户明确指定的语言，否则跟随当前对话的语言。保留 CLI 参数、JSON 键、标识符和诊断原文。

AO 和 SO 都可通过 `commandLine` 直接启动指定程序，支持 `args` 和 `workingDirectory`。宿主不隐式调用 shell 或解释器。工作流显式指定的第三方程序需在目标机器上可用。`http` 读取 `url` 和 `method`。POST 发送 JSON，未指定请求体时使用整个参数对象，其余方法按 GET 处理。SO 也支持读取记忆、写入状态和记忆，并以 UTF-8 写出文件。产物应保存在技能目录之外。恢复 Plan 等待时需提交 `transition_id`、`wait_id` 和唯一的 `result_id`。

对尚未启动的 .NET C# 12 工作流，使用 `loom skill migrate-workflow --input-file original.json --bindings-file review.json --output-file new.json` 或对应的 `loom agent` 命令。审阅文件包含 `translator`、`reviewer` 和 `expressions`，后者将每条 C# 谓词原文映射到已审阅的 Lua 5.4 源码，包含门禁谓词。可选的 `source_sha256` 用于核验原文件。命令检查映射并编译 Lua 谓词，成功后才创建新文件。请保留含两份源码的回执，用代表性输入验证行为。编译成功本身无法证明语义等价。已启动的实例继续使用原运行时及版本。
