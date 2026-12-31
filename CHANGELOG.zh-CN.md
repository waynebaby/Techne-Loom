# 更新日志

[English](CHANGELOG.md)

## 最新变化

精确发布版本见 [beta](packages.beta.zh-CN.md) 和[稳定版](packages.released.zh-CN.md)索引。下文说明 development 分支的变化，旧包保持原有输出约定。

### CLI 兼容性

- stdout 首行给出所需技能及 Designer 版本和完整技能更新目录。版本与 `loom --version` 来自同一次构建。
- 解析 JSON、工作流帧或文件链接时，使用 `loom --no-compat-hint --guide` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1`。环境变量兼容新旧版本。MCP stdio 和内部 Ask 工作进程保持原协议。
- 打包检查将首行、程序身份、能力清单和包内指南逐一与发布版本比对。

### 稳定版和 beta 统一使用 Rust

跨技能增强时，`--skill-root` 指向已安装的 `loom-skill-enhancement` 目录。上下文文件的 `target_skill_path` 填写另一个技能的绝对目录，该目录直接包含 `SKILL.md`。只有增强器自我增强时才省略此字段。工作流副本须存放在两个技能目录之外。新会话请更新完整增强器技能并使用同版运行时。

跨技能增强使用 `target_skill_enhancement`。评审角色说明和运行会话归增强器所有。Designer 按目标技能的模板和契约生成独立候选，编译时只提交该候选。`workflow_file`、`workflow_runtime_copy_json` 和事件日志始终对应原增强会话。完成增强不会自动授权执行目标业务。

稳定版和 beta 的新会话全程使用 Rust 和 Lua 5.4。旧会话沿用原程序。编译器会检查生产者缺失，以及仅部分分支存在生产者的情形。编译证据与执行证据的区别见[运行时指南](docs/zh-cn/guides/rust-native-runtime-guide.md)和[案例文章](docs/zh-cn/articles/skill-unchanged-rules-gated.md)。

### 早期更新

- 修正 Windows 本地产物 URL，改用标准的三斜杠 `file:///C:/...` 形式，替代无效的双斜杠 `file://C:/...` 形式——后者把盘符放在 URL authority 位置，导致宿主无法打开。Linux/macOS 的 URL 原本即符合标准，保持不变。
- 在 `README.md` 与 `README.zh-CN.md` 中建立旗舰落地页。
- 开始搭建公开文档树，并编写 AO/SO guide 源文档。
