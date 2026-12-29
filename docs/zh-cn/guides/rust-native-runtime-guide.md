# 原生 Rust Runtime Guide

[English](../../en/guides/rust-native-runtime-guide.md) | [根目录](../../README.md)

<!-- guide-version:start -->
版本：0.5.14-beta
构建：源码树候选说明；这不能证明 0.5.14-beta package 已发布
<!-- guide-version:end -->


当所选 feed 中存在宿主 RID 对应的精确版本 package 时，beta 优先使用原生 Rust runtime。本源码树 guide 描述候选行为；版本号本身不证明 package 已发布。stable release 仍默认使用自包含 .NET runtime。使用 repository resolver 选择并校验一种 implementation：

```bash
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --mcp skill
```

第一条命令输出所选 apphost 路径；第二条输出 MCP configuration JSON。`--implementation auto` 对 stable 选择 .NET；对 beta 优先选择 Rust，只有确认该 RID 的 Rust package 缺失时才使用同版本 .NET。网络、完整性、解压、guide 或启动失败都会停止选择。C# builder template 使用 `--implementation dotnet`。现有 workflow 和已记录 session 保持其存储的 runtime identity。

Resolver 支持通过 `--feed DIR`、`--cache DIR` 和 `--offline` 使用受控本地 package。可以通过 `--workflow-file PATH` 按 workflow 选择实现；通过 `--mcp agent|skill` 选择 MCP 输出。直接操作 package 前请阅读精确 package index 和[平台检测契约](../reference/runtime/platform-detection.md)。
## 启动原生 SO Workflow

`/loom-plan-execution` 和 `/loom-skill-enhancement` 的 beta 版 SO 模板使用 Lua 5.4 和 `rust-so`。启动时可以通过 `--context-file` 把调用方的初始数据传给 `loom skill run`。

运行 `/loom-plan-execution` 前，先在 `caller.json` 中保存一个 JSON 对象。在它的 `plan` 子对象中，将 `requested_business_outcome` 字符串设为用户已确认的业务目标。收集治理范围时，运行时会把该值写入 `terminal_business_objective`。缺少目标时，运行时会拒绝这次提交并保留原等待点。

```bash
python3 scripts/StartLoomSkill.py loom-plan-execution ./loom-plan-execution--trial.json --context-file ./caller.json --version 0.5.14-beta --feed ./candidate
```

`StartLoomSkill.py` 先解析并校验 runtime，再按 owning skill 的 lock 选择匹配 template，创建全新的外部 workflow 副本，随后 compile 并运行到第一个 boundary。文件必须命名为 `<ownerSkillSlug>--<purpose>.json`；本例中的 `ownerSkillSlug` 为 `loom-plan-execution`。文件必须是新文件并位于 skill 目录之外。只有显式提供本地 `--feed DIR` 时，`--version` 才可覆盖 lock；同时支持 `--offline` 和 `--cache DIR`。通过同一 implementation 恢复同一副本。

候选 CLI 使用 `loom agent <command> ...` 或 `loom skill <command> ...`。普通 workflow 响应封装在 `<ao_property>` 或 `<so_property>` 中，包含一个 JSON frame，其中 `type`、`payload` 与外层 `timestampUtc` 均由两个模块使用。`current_step_kind` 使用 PascalCase 值，例如 `WaitResume`。即使 workflow 正在等待，`status` 的退出码也为 0；run/resume 到达外部等待边界时为 3；失败的 workflow 或命令操作为 2。错误 frame 带有 `diagnostic` 对象，包含 `code`、`field`、`expected` 和 `actual` 信息。仅当 legacy consumer 需要时，才添加 `--output-format rust-v1` 请求不带 wrapper 的 Rust JSON；它不改变 runtime 选择或 workflow 语义。


每个 workflow 副本都会保存 implementation 和精确 runtime version。暂停的 workflow 应继续使用该 implementation 与版本；不要用 Rust resume .NET workflow，也不要用 .NET resume Rust workflow。若要使用另一种 implementation，应从相应 template 创建新的 workflow lineage，并保留原 workflow 与 evidence。

两种 implementation 都提供 `loom agent` 和 `loom skill`；独立提问使用 `loom ask`。Rust CLI 仍是 beta implementation，描述其 evidence 时应限定到已测试的功能与平台。命令名称相同本身不代表行为已经完全一致。
