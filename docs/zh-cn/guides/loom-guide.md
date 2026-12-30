# Techne Loom CLI 与 Runtime 指南

[English](../../en/guides/loom-guide.md) | [根目录](../README.md)

<!-- guide-version:start -->
版本：0.5.23-beta
构建：已发布的 0.5.23-beta 包
<!-- guide-version:end -->

## CLI 输出与版本匹配

普通命令会在 stdout 首行显示运行包要求的技能及内置 Designer 版本，重定向输出和命令报错时也会显示。缺失或不匹配时，请从 [beta 目录](https://github.com/waynebaby/Techne-Loom/tree/development/.agents/skills)或[稳定版目录](https://github.com/waynebaby/Techne-Loom/tree/main/.agents/skills)更新**整个技能目录**，包括子代理、合同、模板和版本锁。目录会随发布更新，新会话启动前请核对精确版本。旧会话继续使用原版本和原可执行文件。

脚本在子命令**之前**加 `--no-compat-hint`，例如 `loom --no-compat-hint --guide` 或 `loom --no-compat-hint skill status --workflow-file run.json`。也可为子进程设置 `LOOM_NO_COMPAT_HINT=1`，兼容不认识该开关的旧版。解析 JSON、工作流帧、Ask 响应和进度链接时请使用这种模式。MCP stdio 和内部 Ask 工作进程始终省略提示。提示本身不会检查或安装文件。

## Guide 输出

Windows 运行 `loom.exe --guide`，Unix 运行 `loom --guide`。命令返回与当前版本匹配的英文 guide 的 `version`、`docs_root`、`guide_path`，以及 workflow/task contract reference 路径。

## 一个 CLI、三个入口和一个共享工具

- `loom agent <command>` 执行 Loom Agent Plan-Execution Orchestrator 命令。
- `loom skill <command>` 执行 Loom Skill Orchestrator 命令。
- `loom ask <start|result|wait>` 是唯一独立提问入口；不要使用 `agent ask` 或 `skill ask`。
- `loom --guide` 会报告共享 runtime 指南和 package 版本。
- `loom progress append --entry-file <entry-file> --output-root <execution-output-root>` 将完整的预备条目追加到已存在的输出目录中的 `progress-report.md`，并输出完整文件 URL。

示例：

```powershell
loom.exe agent compile --workflow-file .\workflow.json
loom.exe skill run --workflow-file .\workflow.json
loom.exe ask start --contract-file .\question-contract.json
```

```bash
loom agent compile --workflow-file ./workflow.json
loom skill run --workflow-file ./workflow.json
loom ask start --contract-file ./question-contract.json
```

文件参数只接受路径，不接受内联内容。命令启动前请先完整创建并关闭输入文件；`loom progress append` 还要求输出目录已存在。

## Runtime Package

稳定版提供八个 .NET 运行包和一个 Abstractions SDK。beta 还提供八个同版 `Techne.Loom.Runtime.Rust.<rid>` 包。beta 自动选择时优先 Rust，新的 `/loom-skill-enhancement` beta 会话全程要求 Rust 和 Lua 5.4。已有会话保留原实现和版本。 请通过[稳定版](../../../packages.released.zh-CN.md)及 [beta](../../../packages.beta.zh-CN.md) 索引选择精确的 RID 包。

解压前验证精确 package 身份、版本、RID、校验和、manifest 与归档路径。直接运行解压后的 apphost；不要启动 DLL，也不要切换到其他 package 或源码构建。

## 模块指南

- [Lua 条件表达式类型、放行规则与回归测试](rust-native-runtime-guide.md#lua-条件表达式的类型)

- [Loom Agent Plan-Execution Orchestrator](ao-guide.md)
- [Loom Skill Orchestrator](so-guide.md)
- [独立提问 Ask](ask-user-guide.md)
- [CLI 与 Host](../architecture/cli-and-hosts.md)
- [Runtime 平台检测](../reference/runtime/platform-detection.md)
