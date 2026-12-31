# SkillOrchestrator Guide

[English](../../en/guides/so-guide.md) | [根目录](../README.md)

<!-- guide-version:start -->
版本：0.5.27-beta
构建：已发布的 0.5.27-beta 包
<!-- guide-version:end -->

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

## Guide 输出

Windows 运行 `loom.exe --guide`，Unix 运行 `loom --guide`。它会返回与当前版本匹配的英文 guide 的 `version`、`docs_root`、`guide_path`，以及同版本 workflow/task contract 文档的绝对路径 `contract_docs_root`、`contract_index_path` 和 `builder_template_path`。

```json
{
  "version": "<package-version>",
  "docs_root": "<absolute-docs-root>",
  "guide_path": "<absolute-guide-path>",
  "contract_docs_root": "<absolute-contract-docs-root>",
  "contract_index_path": "<absolute-contract-index-path>",
  "builder_template_path": "<absolute-builder-template-path>"
}
```

## 信息 Hub

这个固定的 `guide_path` 入口刻意保持简短。先读本页，再根据需要阅读治理执行 flow 和完整 reference。

- [SO Flow](so-guide-flow.md)
- [SO CLI 用法](so-cli-usage.md)
- [SO Guide 完整参考](so-guide-reference.md)
- [Workflow Schema](../reference/workflow-schema.md)
- [Workflow 术语](../../en/architecture/workflow-terminology.md)

## 产品定位

SkillOrchestrator 执行确定性的 workflow 步骤，只有在 workflow 完成或到达需要外部参与的 seam 时才返回。它是受 Loom Skill Orchestrator 治理的 skill 的执行权威。

## 核心流程

1. 绑定精确 SO 版本，并获取一个受支持 RID 的 self-contained package。
2. Windows 运行 `loom.exe --guide`，Unix 运行 `loom --guide`，并读取返回的 guide 路径。
3. 检查被增强的 skill，规划它的输入、输出、route、gate、seam 和 evidence。
4. 使用指定的 workflow designer 创建或刷新 template。
5. compile、检查并确认 template 和 audit artifact。
6. 复制一份 external runtime workflow instance，然后在同一实例上 run/resume，直到形成最终完成证据。

## 正式入口

- Windows 的 `loom.exe skill run` / `loom.exe skill resume` 和 Unix 的 `loom skill run` / `loom skill resume` 是 SO 正式 workflow run。
- `--guide`、`compile`、`status` 和 inspection 命令用于准备或校验。
- guide refresh、template authoring、compile 结果或 blocked 返回本身都不构成治理完成。

## Workflow 文件语言

Workflow 定义文件是 AO、SO 以及受 Loom Skill Orchestrator 治理的 skill 的规范英文信息载体。workflow 自有的 schema 和控制元数据使用英文；用户/业务 payload 和面向用户的本地化输出可以保留来源或请求语言。

## 内容边界

完整的治理流程、被增强 skill 的规则、契约、示例和反模式位于 [SO Guide 完整参考](so-guide-reference.md)。hub 路径继续作为 `guide_path`，完整文档包会携带链接的 flow 与 reference 页面。