# Beta Runtime Package Reference

[Published beta package index](https://github.com/waynebaby/Techne-Loom/blob/development/packages.beta.md)

<!-- package-version-block:start -->
- The current latest published beta runtime version is `0.5.28-beta`.
<!-- package-version-block:end -->

## Choose a runtime and download source

Detect OS, architecture, and Linux libc and select one RID. First reuse a fully validated immutable generation from the shared current-user OS-temp Loom runtime cache, keyed by exact package ID/version/RID/full `.nupkg` SHA-512.

For acquisition, follow the [L0-L6 policy in the plan-execution skill](../SKILL.md#dependency-acquisition-fallback-policy): use managed sources first, and generic CLIs only after L0-L5 are exhausted with explicit per-operation approval.

PowerShell web commands, `curl`, `gh`, `wget`, BITS and equivalent download CLIs all share L6; a direct in-process .NET `HttpClient` call from PowerShell is L3; PowerShell web cmdlets remain L6.

Never install a runtime/downloader. After a failed request, do not automatically switch transports; blocked or denied sources are stops.

## Verify the package

- For NuGet, compare bytes only with exact registration `catalogEntry.packageHash` (no separate NuGet sidecar).
- For GitHub fallback, use the exact `.nupkg.sha512` link from the selected package index and compare it with GitHub package bytes; keep authorities source-specific.

## Extract and launch

<!-- runtime-apphost-invocation:start -->
Before extraction, validate package ID, exact version, RID, nuspec, `runtime.json`, archive paths and sizes, apphost, and English guide assets. Extract only after validation. Run `loom.exe --guide` on Windows or `loom --guide` on Unix as the first runtime operation. After the guide is readable, route this skill's commands through `loom agent`. Set `LOOM_NO_COMPAT_HINT=1` on the child process before parsing CLI output.
<!-- runtime-apphost-invocation:end -->

Use the same extracted apphost for schema/demo, compile, run, and resume. Do not probe for an installed .NET host, use DLL/FDD execution, switch RIDs, or use a floating version. The shared current-user `<OS-temp>/TechneLoom/runtime-cache/` is permitted; no resolver descriptor, fixed bootstrap script, or cache lock is required.

<!-- active-runtime-set:start -->
The 17 beta packages include eight .NET runtimes, eight Rust runtimes and one Abstractions SDK. Use Rust for new sessions and the original host for existing sessions. This skill runs Agent commands through `loom agent`.

| Implementation | RID | Loom runtime package | Version |
| --- | --- | --- | --- |
| Rust | `win-x64` | `Techne.Loom.Runtime.Rust.win-x64` | `0.5.28-beta` |
| Rust | `win-arm64` | `Techne.Loom.Runtime.Rust.win-arm64` | `0.5.28-beta` |
| Rust | `linux-x64` | `Techne.Loom.Runtime.Rust.linux-x64` | `0.5.28-beta` |
| Rust | `linux-arm64` | `Techne.Loom.Runtime.Rust.linux-arm64` | `0.5.28-beta` |
| Rust | `linux-musl-x64` | `Techne.Loom.Runtime.Rust.linux-musl-x64` | `0.5.28-beta` |
| Rust | `linux-musl-arm64` | `Techne.Loom.Runtime.Rust.linux-musl-arm64` | `0.5.28-beta` |
| Rust | `osx-x64` | `Techne.Loom.Runtime.Rust.osx-x64` | `0.5.28-beta` |
| Rust | `osx-arm64` | `Techne.Loom.Runtime.Rust.osx-arm64` | `0.5.28-beta` |
| .NET | `win-x64` | `Techne.Loom.Runtime.win-x64` | `0.5.28-beta` |
| .NET | `win-arm64` | `Techne.Loom.Runtime.win-arm64` | `0.5.28-beta` |
| .NET | `linux-x64` | `Techne.Loom.Runtime.linux-x64` | `0.5.28-beta` |
| .NET | `linux-arm64` | `Techne.Loom.Runtime.linux-arm64` | `0.5.28-beta` |
| .NET | `linux-musl-x64` | `Techne.Loom.Runtime.linux-musl-x64` | `0.5.28-beta` |
| .NET | `linux-musl-arm64` | `Techne.Loom.Runtime.linux-musl-arm64` | `0.5.28-beta` |
| .NET | `osx-x64` | `Techne.Loom.Runtime.osx-x64` | `0.5.28-beta` |
| .NET | `osx-arm64` | `Techne.Loom.Runtime.osx-arm64` | `0.5.28-beta` |
<!-- active-runtime-set:end -->

<!-- abstractions-sdk-version:start -->
## Shared Abstractions SDK (no RID)
Install the version-matched SDK independently of runtime RID selection:
`dotnet add package Techne.Loom.Abstractions --version 0.5.28-beta`
<!-- abstractions-sdk-version:end -->










