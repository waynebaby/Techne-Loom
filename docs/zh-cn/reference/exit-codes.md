# 退出码与错误模型

[English](../../en/reference/exit-codes.md) | [根目录](../README.md)

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

共享的 `loom agent` 和 `loom skill` workflow CLI 使用紧凑的退出码模型。应结合具体命令与 JSON property frame 解读退出码。

## 方向

- `0`：正常完成。即使 workflow 正在等待，`status` 命令也返回 0。
- `2`：workflow 或命令操作失败，包括校验和运行时错误。
- `3`：`run` 或 `resume` 到达外部等待边界，需要后续延续。


更丰富的机器可读细节应放在 JSON payload、诊断文件或事件日志中，而不是扩张成更复杂的数字退出码分类。
