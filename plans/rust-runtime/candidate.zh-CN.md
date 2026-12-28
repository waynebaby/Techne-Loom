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

候选 CI 使用 `scripts/ResolveSharedPackageVersion.py --release-set-file release-set.json --channel beta --include-rust-candidate` 解析一个 beta 版本。该选项会把八个 Rust ID 纳入版本高水位检查，但不会修改 `release-set.json`。候选 manifest 标明 rust 实现、Lua 5.4.9、ABI 1，以及 `candidate-v1` CLI/workflow 契约标签。

独立的 `publish-development.yml` 和 `publish-main.yml` 仍使用当前九包集合：八个 .NET RID 包和 `Techne.Loom.Abstractions`。Rust CI 构建八个 Rust 包，再将它们与八个现有 .NET 包及 Abstractions 组成 17 包候选集合进行检查。它上传短期保存的 CI artifact，不包含 NuGet 或 GitHub Release 发布步骤。

commit `a7a2b870` 的一次候选 CI 运行中，19 个 job 全部成功：[GitHub Actions run 52237776615](https://github.com/waynebaby/Techne-Loom/actions/runs/52237776615)。该运行包含 17 包闭包检查，以及八种 RID 的 native guide/runtime smoke。这项证据仅适用于该精确 commit 和 matrix，不代表更广泛的 parity 或正式发布门槛已经完成。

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

校验成功后，将 Rust 包解压到隔离目录。CI 使用 Python zipfile 解包，随后对每个解包后的 apphost 运行 `loom --guide` 和 `tests/rust/runtime_smoke.py`。该 smoke 覆盖 Lua Build、compile、run、外部 wait、合法 resume、拒绝过期/重复 resume、status，以及 false pass 结果。它不证明与 .NET runtime 完整 feature parity。

共享 engine CI 还会运行 Rust 格式检查、workspace tests、Clippy、第三方 notice 检查和 .NET C ABI smoke。Linux x64 下 .NET smoke 需要刚构建的 native library：

```sh
cd src/rust
cargo +1.90.0 build --release --workspace --locked
cd ../..
LD_LIBRARY_PATH="$PWD/src/rust/target/release" dotnet run --project tests/rust/LuaInteropSmoke/LuaInteropSmoke.csproj -c Release
```

CI 会运行精选的 .NET router、Lua host 和 builder route tests。Rust apphost smoke 是原型检查，不是完整 D01–D03/S/W/X conformance suite 的证据。

[647782cd 的 CI 记录](https://github.com/waynebaby/Techne-Loom/actions/runs/52242681208)显示 11 个任务全部通过。每个 RID 在同一任务中构建 Rust 与 .NET 两个包。CI 在对应平台解包运行，验证 .NET 包内的 Lua 引擎能执行 AO 和 SO 的 Edit 与 Verify。Alpine 在原生 musl 容器内编译动态库。Linux x64 还演练了双实现共存和版本回退。汇总任务核对了 17 个包。

对隔离包源执行以下命令。应从可信构建记录中取得 Base64 编码的 SHA-512。缓存按实现、RID、版本和摘要分开，复用时重新核对文件。CI 同一构建产生的摘要仅验证传输完整性。

```sh
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" rust linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$RUST_PIN"
python3 scripts/InstallRuntimeCandidate.py "$FEED" "$CACHE" dotnet linux-x64 "$LOOM_PACKAGE_VERSION" --sha512 "$DOTNET_PIN"
```

## 许可证与包内容

仓库根目录的 `LICENSE` 是 MIT license，并随每个 Rust 候选包提供。pack 脚本还会包含锁定的 `Cargo.lock`、`src/rust/THIRD-PARTY-NOTICES.md` 和每包生成的 SPDX 2.3 JSON。notice 文件记录锁定 crate 清单与 PUC-Rio Lua 5.4.9 attribution。notice validator 会将 notice 清单与 lock 对照。

这些文件是候选证据，尚未完成正式发布许可证门槛。生成的 SPDX 记录包身份和 lock checksum，但第三方包的 `licenseDeclared` 和 `licenseConcluded` 字段仍为 `NOASSERTION`。本文不声称已完成逐产物 license 对账、漏洞扫描、签名 provenance 或法律审批。参见[依赖评估](open-source-dependency-assessment.md)与[Rust notices](../../src/rust/THIRD-PARTY-NOTICES.md)。

## 回退

当前 Rust 候选仅作为隔离 CI artifact 存在，尚未发布，也不会被当前 package resolver 选中。候选失败不会替换已安装的 .NET 包，也不会更新用户 lock。审查时应将精确候选版本与 CI artifact 一起保留；重跑时使用新的输出目录，不覆盖已有包。

未来若经批准发布 Rust 包，回退必须使用同一来源中先前已发布的精确版本及其 package hash。将 runtime 选择或 package lock 作为一个经过审查的变更恢复，并验证选中的包身份、版本、RID 和 hash。不得使用 `latest`，不得把 NuGet hash 与 GitHub fallback artifact 混用，也不得删除或重写已经发布的包。目前尚未演练生产 Rust 回退流程。

## 尚缺的发布证据

- 在 3e94ddc9 上，八个 RID 均通过 Rust 解包、并发分支、MCP 和双版本隔离演练。两个版本来自同一份源码。正式发布仍需验证历史版本升级和回退。
- 当前 `release-set.json`、acquisition/cache selectors、package indexes、skill locks 和发布 workflow 仍定义九个 .NET 包集合。
- D01–D03 shared vectors 已由 Rust integration test 和 .NET LuaInteropSmoke 执行；更广泛的 workflow、CLI、MCP、Ask、恢复和跨 runtime conformance 仍未完成。
- 当前 Rust CLI/workflow 实现仍是原型。候选 smoke 不证明 AO/SO 或 .NET workflow 行为已完整对齐。
- 正式发布审批仍需八个目标平台的 package 运行、精确 17 包闭包证据、升级/回退演练、包 provenance，以及逐产物依赖、许可证、notice、SBOM 和安全对账。

请结合[conformance 计划](../rust-runtime-conformance-plan.md)阅读本文。当前候选 CI 定义见 [rust-runtime-ci.yml](../../.github/workflows/rust-runtime-ci.yml)。

