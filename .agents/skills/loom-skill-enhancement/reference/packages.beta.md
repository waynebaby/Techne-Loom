# Beta Runtime Package Reference

[Published beta package index](https://github.com/waynebaby/Techne-Loom/blob/development/packages.beta.md)

<!-- package-version-block:start -->
- The current latest published beta runtime version is `0.5.26-beta`.
<!-- package-version-block:end -->

<!-- active-runtime-set:start -->
The 17 beta packages include eight .NET runtimes, eight Rust runtimes and one Abstractions SDK. Use Rust for new sessions and the original host for existing sessions. This skill runs Skill commands through `loom skill`.

| Implementation | RID | Loom runtime package | Version |
| --- | --- | --- | --- |
| .NET | `win-x64` | `Techne.Loom.Runtime.win-x64` | `0.5.26-beta` |
| .NET | `win-arm64` | `Techne.Loom.Runtime.win-arm64` | `0.5.26-beta` |
| .NET | `linux-x64` | `Techne.Loom.Runtime.linux-x64` | `0.5.26-beta` |
| .NET | `linux-arm64` | `Techne.Loom.Runtime.linux-arm64` | `0.5.26-beta` |
| .NET | `linux-musl-x64` | `Techne.Loom.Runtime.linux-musl-x64` | `0.5.26-beta` |
| .NET | `linux-musl-arm64` | `Techne.Loom.Runtime.linux-musl-arm64` | `0.5.26-beta` |
| .NET | `osx-x64` | `Techne.Loom.Runtime.osx-x64` | `0.5.26-beta` |
| .NET | `osx-arm64` | `Techne.Loom.Runtime.osx-arm64` | `0.5.26-beta` |
| Rust | `win-x64` | `Techne.Loom.Runtime.Rust.win-x64` | `0.5.26-beta` |
| Rust | `win-arm64` | `Techne.Loom.Runtime.Rust.win-arm64` | `0.5.26-beta` |
| Rust | `linux-x64` | `Techne.Loom.Runtime.Rust.linux-x64` | `0.5.26-beta` |
| Rust | `linux-arm64` | `Techne.Loom.Runtime.Rust.linux-arm64` | `0.5.26-beta` |
| Rust | `linux-musl-x64` | `Techne.Loom.Runtime.Rust.linux-musl-x64` | `0.5.26-beta` |
| Rust | `linux-musl-arm64` | `Techne.Loom.Runtime.Rust.linux-musl-arm64` | `0.5.26-beta` |
| Rust | `osx-x64` | `Techne.Loom.Runtime.Rust.osx-x64` | `0.5.26-beta` |
| Rust | `osx-arm64` | `Techne.Loom.Runtime.Rust.osx-arm64` | `0.5.26-beta` |
<!-- active-runtime-set:end -->

Detect exactly one host RID from OS, architecture, and Linux libc. First reuse a fully validated immutable generation from the shared current-user OS-temp Loom runtime cache, keyed by exact package ID/version/RID/full `.nupkg` SHA-512; on a miss, check the standard NuGet cache or acquire only the exact locked package. For NuGet, validate bytes only against exact registration `catalogEntry.packageHash`, without a separate NuGet sidecar. For GitHub fallback, follow the exact `.nupkg.sha512` link in the selected package index and verify it against GitHub package bytes; keep authorities source-specific.

<!-- runtime-apphost-invocation:start -->
Before extraction, validate package ID, exact version, RID, nuspec, `runtime.json`, archive paths and sizes, apphost, and English guide assets. Extract only after validation. Run `loom.exe --guide` on Windows or `loom --guide` on Unix as the first runtime operation. After the guide is readable, route this skill's commands through `loom skill`. Set `LOOM_NO_COMPAT_HINT=1` on the child process before parsing CLI output.
<!-- runtime-apphost-invocation:end -->

Use the same extracted apphost for schema/demo, compile, run, and resume. No installed .NET host, DLL/FDD mode, runtime resolver, launch descriptor, or fixed bootstrap script is required. The shared current-user `<OS-temp>/TechneLoom/runtime-cache/` is the allowed generation cache; do not add a cache lock. Failed integrity, extraction, startup, or guide checks fail closed.

<!-- abstractions-sdk-version:start -->
## Shared Abstractions SDK (no RID)
Install the version-matched SDK independently of runtime RID selection:
`dotnet add package Techne.Loom.Abstractions --version 0.5.26-beta`
<!-- abstractions-sdk-version:end -->










