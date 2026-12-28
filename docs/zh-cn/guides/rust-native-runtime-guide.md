# 原生 Rust Runtime Guide

[English](../../en/guides/rust-native-runtime-guide.md) | [根目录](../../README.md)

<!-- guide-version:start -->
版本：0.5.14-beta
构建：已发布的 0.5.14-beta 包
<!-- guide-version:end -->


当 beta release 已发布宿主 RID 对应的精确版本 package 时，beta 优先使用原生 Rust runtime。stable release 仍默认使用自包含 .NET runtime。使用 repository resolver 选择并校验一种 implementation：

```bash
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --mcp skill
```

第一条命令输出所选 apphost 路径；第二条输出 MCP configuration JSON。`--implementation auto` 对 stable 选择 .NET；对 beta 优先选择 Rust，只有确认该 RID 的 Rust package 缺失时才使用同版本 .NET。网络、完整性、解压、guide 或启动失败都会停止选择。C# builder template 使用 `--implementation dotnet`。现有 workflow 和已记录 session 保持其存储的 runtime identity。

Resolver 支持通过 `--feed DIR`、`--cache DIR` 和 `--offline` 使用受控本地 package。可以通过 `--workflow-file PATH` 按 workflow 选择实现；通过 `--mcp agent|skill` 选择 MCP 输出。直接操作 package 前请阅读精确 package index 和[平台检测契约](../reference/runtime/platform-detection.md)。

## 启动原生 SO Workflow

`/loom-plan-execution` 和 `/loom-skill-enhancement` 的 beta 原生 SO template 是绑定 `rust-so` 的 Lua 5.4 workflow。创建外部执行副本并启动：

```bash
python3 scripts/StartLoomSkill.py loom-plan-execution ./workflow.json --version 0.5.14-beta --feed ./candidate
```

Helper 默认读取 owning skill 的精确 runtime lock；根据所选 package 物化 Rust beta 或 legacy .NET template；设置 runtime version；compile 外部副本并运行至第一个 boundary。只有显式提供本地 `--feed DIR` 时，`--version` 才可覆盖 lock；同时支持 `--offline` 和 `--cache DIR`。通过同一 implementation 恢复同一外部 workflow 副本。

## Runtime Identity

每个 workflow 副本都会保存 implementation 和精确 runtime version。暂停的 workflow 应继续使用该 implementation 与版本；不要用 Rust resume .NET workflow，也不要用 .NET resume Rust workflow。若要使用另一种 implementation，应从相应 template 创建新的 workflow lineage，并保留原 workflow 与 evidence。

两种 implementation 都提供 `loom agent` 和 `loom skill`；独立提问使用 `loom ask`。Rust CLI 仍是 beta implementation，描述其 evidence 时应限定到已测试的功能与平台。命令名称相同本身不代表行为已经完全一致。
