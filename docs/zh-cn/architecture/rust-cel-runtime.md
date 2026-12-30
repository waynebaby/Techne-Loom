# Rust 与 .NET 双运行时及共享 Lua

[English](../../en/architecture/rust-cel-runtime.md) | [架构索引](../../en/architecture/README.md) | [实施计划](../../../plans/rust-runtime-conformance-plan.md)

## 状态

稳定版提供八个 .NET 运行包和一个 Abstractions SDK。beta 还提供八个同版 `Techne.Loom.Runtime.Rust.<rid>` 包。beta 自动选择时优先 Rust，新的 `/loom-skill-enhancement` beta 会话全程要求 Rust 和 Lua 5.4。已有会话保留原实现和版本。

beta 的 .NET 运行时默认使用 C# 12 与 Roslyn，也支持显式绑定 Lua 5.4。Rust 使用 Lua 5.4。`migrate-workflow` 只适用于未启动的草稿，使用前应编译新副本。

## 合同归属

迁移复用当前规范合同：

- `runtimeBinding` 标识拥有执行权的 runtime 与 CLI。
- `expressionBinding` 标识 language、language version、contract id/version、`requiredExpressionCapabilities` 与 `compileFeedbackContract`。
- `ExpressionDefinition` 承载 `kind`、`source`、`entryPoint` 与 `resultType`。
- 编译成功与失败都遵循 `detailedCompileFeedbackV1` 的 `ExpressionCompileFeedback`。
- context 路径与类型只由所属 workflow 的版本化 context catalog 定义。

每个 workflow 只有一个 root binding，不支持 per-node 或 per-gate language override。现有 C# binding 与 Roslyn policy 继续服务 .NET workflow；Lua 使用自己的版本化 binding 与 capability contract。遇到未知 language、version、capability 或 contract revision 时必须 fail closed。

## 共享 Lua Engine

共享引擎通过 `mlua` 嵌入 PUC-Rio Lua 5.4，并锁定 Lua 源码、工具链、feature 与构建配置。Rust 通过 Rust API 调用该引擎；.NET 通过版本化 C ABI 调用相同的已编译引擎。两个宿主共享相同 Lua 实现与脚本语义，不分别携带独立解释器。

Lua 仅能对 typed values 与只读 context API 执行确定性同步操作。条件必须返回实际 boolean，不能用 Lua truthiness 代替。Build/Edit/Verify 返回 typed tables，由宿主校验和序列化。Lua 不读写 workflow 文件，不访问网络或进程，不持久化 workflow 状态，也不能绕过内置校验。文件 I/O、canonical JSON、模型校验、状态、持久化与 audit 都归 apphost 管理。

引擎必须拒绝 binary chunk 与含糊 table，保留精确数字语义或返回结构化错误，隔离每次调用状态，并限制执行和内存预算。这些机制只约束受信任且经过 review 的 workflow source，不是对恶意代码的 sandbox。 .NET C ABI 必须定义 ownership、allocation、release、UTF-8、cancel、concurrency 与 error boundary；exception 或 panic 不得越过 ABI。

## 迁移与兼容性

1. 保持现有 C# 与 Roslyn 路线可用并持续测试。
2. 先在 .NET host 验证 Lua engine，包括 Build/Edit/Verify、diagnostics、资源行为及 C# regression tests。
3. 把同一引擎集成到 Rust，再将两个 apphost 与固定的 .NET conformance cases 对照。
4. AO 与 SO 继续作为独立 runtime 实现，共用模型和脚本能力；两者不相互调用。
5. Skill 从 C# 迁移到 Lua 时保留 C# source，并记录 translated source、translator identity、review、binding 变更、compile feedback 与 runtime 选择。runtime 不自动翻译。
6. 只有持久化与 lineage 合同证明后，才承诺跨 runtime 恢复运行中的实例。现有 C# instance 仍由其所属 .NET runtime 恢复。

## 包与版本管理

开发分支的版本任务为全部 17 个 beta 包提供同一个精确版本。稳定通道目前有 9 个包。更新锁之前按通道验证整套包。

NuGet 仍是主要分发渠道，并沿用当前精确版本 GitHub fallback policy。每个 RID artifact 都要包含 runtime manifest、guide 与合同文档、必要许可证声明，以及可关联到 artifact 的 SBOM。NuGet 没有 package dependency，不代表没有 vendored 或静态链接的第三方代码。

## 验证门限

`plans/rust-runtime-conformance-plan.md` 是实施依据，门限包括：

- 固定并 review .NET 预期结果，由进程 adapter 调用真实 apphost；
- 严格结构与行为比较，不排序数组，不混同 false 和 null；
- 共享引擎、C ABI 生命周期及 C# 回归测试；
- AO/SO、持久化、wait/resume、Ask、MCP 与 CLI conformance；
- 八种 RID 均在目标环境构建并 smoke test；
- 单一精确版本 release-set 闭包及安装/回退演练；
- 对真实 artifact 提供 dependency lock、third-party notices 与 SBOM 证据。

测试映射、双运行时工作流对照和平台矩阵见 [Rust 测试说明](../../../tests/rust/parity.md)与 [CI 流程](../../../.github/workflows/rust-runtime-ci.yml)。请核对目标发布提交的运行结果。
