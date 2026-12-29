# 平台检测步骤

[English](../../../en/reference/runtime/platform-detection.md)

本契约适用于统一 Loom runtime 及需要获取它的 skill。每个自包含 runtime package 都为一个受支持 RID 提供相同的 `loom` apphost。

## 版本与包范围

使用 owning skill 的 checked-in lock 或版本区块中的精确版本。直接调用者从 package index 选择 channel。不要解析 `latest`、使用版本范围或替换为相邻版本。

stable NuGet 发布集合包含 8 个 .NET `Techne.Loom.Runtime.<rid>` package，另有一个相同精确版本和渠道的无 RID `Techne.Loom.Abstractions` 契约 SDK。beta release 也可能包含 `Techne.Loom.Runtime.Rust.<rid>` package。AO 与 SO 仍是由 `loom agent` 和 `loom skill` 调用的独立实现模块，不是不同的 CLI 或 release version。

## Implementation 选择

从 repository checkout 使用唯一 runtime resolver：

```bash
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --implementation dotnet
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --workflow-file ./existing-workflow.json
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --mcp skill
```

普通调用时 resolver 返回 apphost 路径；提供 `--mcp agent` 或 `--mcp skill` 时返回 MCP configuration JSON。若 helper 能识别一个受支持的 host RID，`--rid` 可省略。`--feed`、`--cache` 和 `--offline` 分别选择本地 package feed、cache 目录和 offline mode。

`--implementation auto` 对 stable version 选择 .NET。对 beta version 优先选择精确版本 Rust package；只有确认对应 RID 的 Rust package 缺失时，才允许选择同版本 .NET package。timeout、redirect、hash mismatch、不安全 archive、guide 无效或 startup 失败都不代表 package 缺失，不能触发 fallback。

候选命令使用 `loom agent <command> ...` 或 `loom skill <command> ...`。普通输出封装为 `<ao_property>` 或 `<so_property>`，内部 JSON 含 `type`、`payload`，两个模块共用外层时间戳字段 `timestampUtc`。两个模块的 `current_step_kind` 都使用 PascalCase，例如 `WaitResume`。即使 workflow 正在等待，`status` 的退出码也为 0；run/resume 到达外部等待边界时为 3；失败时为 2。错误 frame 带有 `diagnostic` 对象，包含 `code`、`field`、`expected` 和 `actual`。`--output-format rust-v1` 为 legacy consumer 请求不带 wrapper 的 Rust JSON 兼容响应；它不代表候选已发布，也不改变 workflow 状态。只有匹配的 package index 标明精确版本和 RID 已发布后，才能将其描述为已发布版本。

对于 beta Lua 5.4 SO template，运行 `python3 scripts/StartLoomSkill.py <skill> <external-workflow.json>` 可读取 skill lock 并选择匹配 template。只有配合可信本地 `--feed DIR` 时才可提供 `--version <version>` 覆盖 lock；也支持 `--offline` 和 `--cache DIR`。Helper compile 外部 workflow 副本并运行至初始 boundary。后续使用同一 implementation 恢复该文件。输出必须是 skill 目录外的新文件，并命名为 `<ownerSkillSlug>--<purpose>.json`（例如 `loom-plan-execution--trial.json`）。

C# Build/Edit template 与 legacy C# workflow 使用 `--implementation dotnet`。现有 workflow 和已记录 session 始终绑定其存储的 runtime identity。解析已有 workflow 时传入 `--workflow-file` 以保留绑定。不要把 paused session 复制到另一个 implementation，也不要改写其 binding。

## 检测唯一 RID

宿主根据操作系统、CPU 架构和 Linux libc 检测并选择一个受支持的 RID：

```text
win-x64
win-arm64
linux-x64
linux-arm64
linux-musl-x64
linux-musl-arm64
osx-x64
osx-arm64
```

检测存在歧义时不要猜测。不要跨 OS、架构或 libc 选择。没有匹配的受支持 RID 时，返回明确诊断并停止。

## 获取精确包

只获取所选 RID 对应的精确 implementation package：Rust 使用 `Techne.Loom.Runtime.Rust.<rid>`，.NET 使用 `Techne.Loom.Runtime.<rid>`。首先在当前用户 OS temp 共享缓存 `<OS-temp>/TechneLoom/runtime-cache/` 中查找并复用经过校验的 generation。Generation identity 由精确 package ID、版本、RID 和完整、已验证 `.nupkg` SHA-512 组成；复用前重新计算哈希并校验 package identity。

缓存未命中时，再检查标准 NuGet global-packages cache 中是否有通过校验的精确包。新建或修复 generation 必须先暂存并校验，再原子发布；不得覆盖其他有效或正在使用的 generation。

下载的 NuGet package 必须与精确 registration catalog entry 中的 Base64 `packageHash` 匹配。同版本 GitHub Release asset 只允许作为回退，并且必须通过对应 `.nupkg.sha512` sidecar 校验。使用精确文件名，不要浮动版本。使用本 checkout resolver 作为唯一 implementation selector；不要添加第二个 resolver，也不要因为 integrity 或 startup 错误切换 implementation。

### NuGet SHA-512 排查

针对精确 package ID 和版本，获取 `https://api.nuget.org/v3/registration5-semver1/<lowercase-package-id>/<version>.json`，跟随所选条目的 `catalogEntry` 链接并读取其 `packageHash`。请对原始 `.nupkg` 字节计算哈希，不要对解压后的文件计算。

```powershell
$expectedHex = [BitConverter]::ToString([Convert]::FromBase64String($packageHash)).Replace('-', '')
$actualHex = (Get-FileHash -LiteralPath $packagePath -Algorithm SHA512).Hash
if ($actualHex -ine $expectedHex) { throw 'The package does not match the NuGet registration SHA-512.' }
```

哈希不匹配或无法获取 registration metadata 时，不要解压或发布 package；保留 expected/actual hash 和失败证据。只可回退到 sidecar 匹配且校验通过的同版本 GitHub asset；否则停止。

## 解压前校验

把 `.nupkg` 当作 ZIP 内容处理。解压前校验：

- package ID、精确版本、RID、SHA-512 和根 nuspec identity
- `tools/<rid>/runtime.json` 中的 product `loom`、版本、RID、`loom` apphost、docs root 和 guide path
- 预期的 `loom.exe`（Windows）或 `loom`（Unix-like）apphost 与完整英文 guide 文件树
- 压缩包大小、条目大小、重复路径、路径穿越和意外文件

任何不匹配或不安全的压缩包都必须拒绝。只有通过校验后，才可将 package 解压到每次运行专用的外部目录；Unix 需要时设置可执行权限。`runtime.json` 记录 package identity，不是 launch descriptor。

## 先运行 Guide

解压后，先使用所选 apphost 运行 `--guide`。Rust package 使用对应 Rust apphost；.NET package 使用其自包含 apphost。不使用共享 host DLL 启动模式。

只接受成功返回的 JSON，并校验精确版本、绝对 `docs_root` 和 `guide_path`、guide 路径位于 docs root 内且文件可读。失败 stderr 不能作为 guide evidence。获取、校验、解压、启动或 guide 检查失败时，必须停止并保留失败证据。

通过 guide gate 后，使用同一个已解压 apphost 通过 `loom agent` 和 `loom skill` 生成 schema/demo、compile、run 和 resume。独立提问只使用顶层 `loom ask`。apphost 启动后的命令错误就是命令失败，不能回退到其他 package 或 implementation。dispatch 后不得更换 RID、版本、workflow copy、implementation 或 package source。
