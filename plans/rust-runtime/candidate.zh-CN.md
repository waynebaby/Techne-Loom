# Rust runtime 候选版：构建、测试与回退

本文记录当前 `feature/rust-runtime` 分支中的隔离 Rust 候选流程。候选构建是供审查的产物，不表示 Rust runtime 已发布、已支持全部八种 RID，或已加入当前正式发布集合。

English version: [candidate.md](candidate.md).

## 候选身份与版本

候选包 ID 为 `Techne.Loom.Runtime.Rust.<rid>`：

| RID | Rust target |
|---|---|
| `win-x64` | `x86_64-pc-windows-msvc` |
| `win-arm64` | `aarch64-pc-windows-msvc` |
| `linux-x64` | `x86_64-unknown-linux-gnu` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` |
| `linux-musl-x64` | `x86_64-unknown-linux-musl` |
| `linux-musl-arm64` | `aarch64-unknown-linux-musl` |
| `osx-x64` | `x86_64-apple-darwin` |
| `osx-arm64` | `aarch64-apple-darwin` |

候选 CI 用 `scripts/ResolveSharedPackageVersion.py --release-set-file release-set.json --channel beta --include-rust-candidate` 解析共享 beta 版本。八个 Rust 包的 ID 均参与版本高水位检查。Rust 清单声明 Lua 5.4.9、ABI 1、工作流契约 `candidate-v1` 和命令行契约 `candidate-v2`。双端行为见[共同输出基线](cli-parity.md)。

恢复后的 `development` 发布线包含八个 .NET RID 包和 `Techne.Loom.Abstractions`。本隔离分支保留双平台 beta 发布流程。分支上的 Rust Runtime CI 还校验同版本的八个 Rust 包，共 17 个包。该 CI 仅上传临时验收产物，不向 NuGet 或 GitHub Release 发布。

workflow 定义了 17 包闭包检查，以及每种 RID 的 native package 解包和 smoke 步骤。本文不报告当前 tree 的 CI 通过状态；引用证据前必须核对对应 run 的精确 commit 和 matrix。

## 构建

workspace 在 `src/rust/rust-toolchain.toml` 固定 Rust 1.90.0。Cargo 依赖和 vendored Lua 5.4.9 固定在 `src/rust/Cargo.lock`；engine 使用 mlua 0.12.3，并启用 `lua54` 和 `vendored`。

本地 Linux x64 开发命令：

```sh
export LOOM_PACKAGE_VERSION="$(python3 scripts/ResolveSharedPackageVersion.py --release-set-file release-set.json --channel beta --include-rust-candidate)"
cd src/rust
cargo +1.90.0 build --release --workspace --locked
cargo +1.90.0 test --workspace --locked
cargo +1.90.0 fmt --all -- --check
cargo +1.90.0 clippy --workspace --all-targets --locked -- -D warnings
cd ../..
python3 plans/rust-runtime/validate-rust-notices.py
```

CI matrix 使用 Windows、Linux 和 macOS 原生 runner 构建上述八种 target。Linux musl job 安装 musl 工具，并在 Alpine 中运行解包后的 apphost。仅交叉编译成功不能作为目标平台运行证据。

如需在本地打包一个已构建的 apphost，请使用新的空输出目录和精确候选版本：

```sh
python3 scripts/RustCandidate.py pack linux-x64 "$LOOM_PACKAGE_VERSION" src/rust/target/release/loom /tmp/loom-rust-candidate
```

请将示例版本和 target binary 换成候选构建实际使用的版本和二进制文件。Windows 文件名为 `loom.exe`。pack 命令拒绝覆盖已有包，并生成 NuGet 格式的 `.nupkg` 和 base64 SHA-512 sidecar。

## 校验、解包与测试

闭包校验器要求目录中有同一精确版本的 17 个包，并检查包身份、Rust metadata 和每个包的 SHA-512 sidecar。目录应包含八个 .NET 候选包、八个 Rust 候选包及 Abstractions：

```sh
python3 scripts/RustCandidate.py validate "$LOOM_PACKAGE_VERSION" /path/to/17-package-candidate
```

校验成功后，将 Rust 包解压到隔离目录。workflow 使用 Python zipfile 解包，并对 apphost 运行 `loom --guide` 和 smoke 脚本。`runtime_smoke.py` 检查 Lua Build、compile、run、外部 wait、合法 resume、拒绝过期/重复 resume、status、false pass、workflow 内嵌 events、`.events.jsonl` 投影和 audit 重试行为。其他 smoke 脚本覆盖 loopback Ask（包括 file/audio 附件）、offline Ask、fan-out 和 MCP。这些定向检查不能证明与 .NET 的完整功能或状态 parity。

workflow 还定义了 Rust 格式检查、workspace tests、Clippy、第三方 notice 检查和 .NET C ABI smoke。Linux x64 的 .NET smoke 使用刚构建的 native library：

```sh
cd src/rust
cargo +1.90.0 build --release --workspace --locked
cd ../..
LD_LIBRARY_PATH="$PWD/src/rust/target/release" dotnet run --project tests/rust/LuaInteropSmoke/LuaInteropSmoke.csproj -c Release
```

workflow 会运行精选的 .NET router、Lua host 和 builder-route tests。`compare_mcp.py` 比较捕获的 X04/X05 初始化结果和八个工具 schema、检查公共参数约束，并比较 X02 无效调用的协议结果。这是有边界的 MCP surface 证据，不覆盖所有工具行为，也不能证明广泛的跨 runtime parity。Rust apphost smokes 不是完整 D01–D03/S/W/X conformance suite。

workflow 会在解析后的候选版本下构建 Rust 和 .NET 包，并运行解包后的 apphost，验证 .NET apphost 随包携带的 Lua engine 能执行 AO/SO Lua Edit 和 Verify。Alpine 路径在原生 musl 容器中构建动态库。Linux x64 还定义了双实现获取、回退和历史 .NET workflow 恢复步骤。汇总 job 校验 17 包闭包。这些是已配置的检查；结果必须根据实际 run 和 commit 单独确认。

对隔离包源执行以下命令。应从可信构建记录中取得 Base64 编码的 SHA-512。缓存按实现、RID、版本和摘要分开，复用时重新核对文件。CI 同一构建产生的摘要仅验证传输完整性。

```sh
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" rust linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$RUST_PIN"
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" dotnet linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$DOTNET_PIN"
```

## 许可证与包内容

仓库根目录的 `LICENSE` 是 MIT license，并随每个 Rust 候选包提供。每个 Rust package 还包含锁定的 `Cargo.lock`、`THIRD-PARTY-NOTICES.md`、收集的 `THIRD-PARTY-LICENSES.txt` 文本以及 RID 专属 SPDX 2.3 文件。.NET runtime pack 路径会加入相同的 Rust notice/license/lock 文件，并根据 self-contained bundle 和解析后的 .NET dependency graph 生成 managed SBOM。Abstractions SDK package 单独检查：项目没有 `PackageReference`，如果 nuspec 声明 dependency，候选 evidence 生成会 fail closed。notice validator 将 Rust notice inventory 与 lock 对照。

Rust SPDX 文件使用 notice inventory 中锁定 crate 的 declared license expression，并包含 package checksum；第三方 `licenseConcluded` 仍为 `NOASSERTION`。managed SBOM 对没有 license conclusion 的 bundled .NET 组件也保留 `NOASSERTION`。`mlua-sys` 的 MIT 许可文本取自同一上游提交的 `mlua` 源码包，两个包的源码元数据均指向该提交。这些是候选证据，不代表已完成逐产物法律对账、漏洞审查、签名 provenance 或正式发布批准。参见[依赖评估](open-source-dependency-assessment.md)、[Rust notices](../../src/rust/THIRD-PARTY-NOTICES.md)和[收集的许可证文本](../../src/rust/THIRD-PARTY-LICENSES.txt)。

## 复现跨宿主轨迹

在仓库根目录执行以下命令。两个变量分别指向 .NET 和 Rust 可执行文件，输出目录应为空。

```sh
python3 plans/rust-runtime/compare_installed_cli.py "$DOTNET_LOOM" "$RUST_LOOM" "$LOOM_PACKAGE_VERSION"
python3 plans/rust-runtime/compare_workflows.py --dotnet-apphost "$DOTNET_LOOM" --rust-apphost "$RUST_LOOM" --artifacts "$OUTPUT"
python3 plans/rust-runtime/compare_subtitle.py --dotnet-apphost "$DOTNET_LOOM" --rust-apphost "$RUST_LOOM" --artifacts "$OUTPUT/subtitle"
python3 plans/rust-runtime/compare_enhancement.py --dotnet-apphost "$DOTNET_LOOM" --rust-apphost "$RUST_LOOM" --artifacts "$OUTPUT/enhancement"
```

两个宿主分别运行等价的 C# 和 Lua 条件，每次操作均启动新进程。脚本逐步核对状态、节点、上下文、分支等待标识、取消原因和转换结果，并根据各自的工作流核验 Rust 执行记录、SO 历史和审计快照、AO 事件。结果保存在 `comparison.json`。CI 要求 `runtime-regression/index.json` 覆盖全部 17 个登记案例。独立的 `package-evidence` 产物包含 17 份 SPDX 清单及对应包的摘要。

## 回退

审查时保留本次候选的精确版本和本地包源，使用隔离缓存。新建 beta 会话可在同版本包可用时优先选用 Rust。已有实例保持绑定原实现和原版本。候选失败时保留已安装的 .NET 包和现有锁文件。

workflow 的回退演练会 checkout Rust source commit `1517f1e26d3b898caea7d94f3a2c93b2dbfc70c6`，单独构建，并以合成版本 `0.0.0-beta` 打包。Linux x64 会检查精确 package 选择，并在先前版与候选 apphost 之间切换；各 RID job 的 native rollback smoke 也会接收两个 apphost。这是固定 source 的回退演练，不是回退到已发布 Rust package 或历史正式版本。Linux x64 workflow 还会调用 `historical_smoke.py`：从仓库 skill lock 读取精确 SO runtime 版本、验证 NuGet registration SHA-512，并测试候选切换前后的 workflow ownership/recovery。生产 package 回退仍未演练。

## 尚缺的发布证据

- RID matrix 定义了 native package 解包、fan-out、MCP 和双 apphost 隔离 smoke。Linux x64 package 回退组合使用上文固定的先前 source commit 和合成版本 `0.0.0-beta`；两个 source 版本不同。没有测试已发布 Rust package 的升级或降级。
- 双平台候选的合并和发布需另行批准。当前已发布的 .NET 单平台 development 版本不含本次 CLI 变更。
- 案例覆盖选定的工作流路径和公共 CLI 参数。原始事件格式、并发调度、浏览器交互和 .NET 专用创作工具仍有各自的验证边界。
- 当前 Rust CLI/workflow 实现仍是原型。候选 smoke 不证明 AO/SO 或 .NET workflow 行为已完整对齐。
- 正式发布审批仍需可核实的目标平台运行证据、拟发布版本的精确 17 包闭包证据、已发布版本的升级/回退演练、package provenance，以及最终逐产物依赖、许可证、notice、SBOM 和安全对账。

请结合[conformance 计划](../rust-runtime-conformance-plan.md)阅读本文。当前候选 CI 定义见 [rust-runtime-ci.yml](../../.github/workflows/rust-runtime-ci.yml)。
