# 安装与运行

[English](../../en/getting-started/install.md) | [根目录](../README.md)

稳定版和 beta 的新会话均要求 `Techne.Loom.Runtime.Rust.<rid>`。CLI、提问、MCP、设计、审查和执行全程使用同一份已验证的 Rust 程序，新工作流使用 Lua 5.4。Rust 缺失或校验失败时停止启动。已有 Rust 和 .NET 会话继续使用各自原来的实现和精确版本。

## 使用已发布的包

从 [beta](../../../packages.beta.zh-CN.md) 或[稳定版](../../../packages.released.zh-CN.md)索引选择精确版本、实现和 RID，按照[平台检测及校验步骤](../reference/runtime/platform-detection.md)验证。解压后的程序自带运行环境。在 `tools/<rid>` 下运行以下命令，Windows 上将 `./loom` 换成 `.\loom.exe`。

```sh
./loom --guide
./loom --no-compat-hint --version
./loom --no-compat-hint --capabilities
./loom skill ls .
```

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

最后一条命令列出当前目录并写出进度和结果帧。读取最后一个 `<so_property>` 块获取结果。旧包没有全局开关时请用环境变量。

## 从源码构建

开发环境使用 Git、.NET SDK 9 和 Rust 1.90。原生 Lua 库和测试命令见[贡献指南](../../../CONTRIBUTING.zh-CN.md)及 [Rust 测试说明](../../../tests/rust/parity.md)。
