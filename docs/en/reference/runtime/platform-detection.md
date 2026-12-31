# Platform Detection Steps

[中文](../../../zh-cn/reference/runtime/platform-detection.md)

This contract applies to the unified Loom runtime and the skills that acquire it. Each self-contained runtime package contains the same `loom` apphost for exactly one supported RID.

## Version And Package Scope

Use the exact version from the owning skill's checked-in lock or version block. Direct callers choose a channel from the package indexes. Never resolve `latest`, use a version range, or substitute a neighboring version.

Each channel publishes 17 packages at one exact version. The eight Rust packages serve new sessions, the eight .NET packages support compatibility, and `Techne.Loom.Abstractions` is the no-RID SDK.

## Implementation Selection

Select the exact package from the owning skill lock or package index. Run the selected package's apphost directly:

```bash
loom --version
loom --capabilities
loom --guide
```

Both stable and beta require `Techne.Loom.Runtime.Rust.<rid>` for every new session. Use one verified Rust apphost for CLI, Ask, MCP, design, review and execution. New workflows use Lua 5.4. Missing or invalid Rust blocks startup. Resume existing Rust and .NET sessions with their original implementation and exact version.

## Detect One RID

The host agent detects OS, architecture, and Linux libc, then selects exactly one supported RID:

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

Do not guess when detection is ambiguous. Do not cross OS, architecture, or libc boundaries. Fail with a concrete diagnostic if no supported RID matches.

## Acquire The Exact Package

Acquire only the exact selected implementation package for the selected RID: `Techne.Loom.Runtime.Rust.<rid>` for Rust or `Techne.Loom.Runtime.<rid>` for .NET. First reuse a validated generation in the shared current-user OS-temp cache at `<OS-temp>/TechneLoom/runtime-cache/`. A generation is identified by the exact package ID, version, RID, and full verified `.nupkg` SHA-512; recompute the hash and verify package identity before reuse.

On a cache miss, check the standard NuGet global-packages cache for a validated exact package before downloading. Stage and validate new or repaired generations, then publish atomically; never overwrite a different valid or in-use generation.

Verify NuGet bytes against the exact registration catalog entry’s Base64 `packageHash`. Only with explicit approval use a same-version GitHub asset with its matching `.nupkg.sha512`. Do not switch implementations.

Use a verified Rust apphost to run `loom --no-compat-hint runtime resolve --version <exact>` or `loom --no-compat-hint runtime resolve --skill-root <owner>` for an SO lock. The result is the absolute apphost path. Add `--mcp skill` or `--mcp agent` for an MCP configuration. Use `--workflow-file <path>` for a saved session, with its original `--version` if the old file predates version pins. `--describe` only shows the selection. `--offline` limits acquisition to verified cache entries or an explicitly trusted local `--feed` with matching SHA-512 sidecars. No Python launcher is required.

### NuGet SHA-512 Troubleshooting

For the exact package ID and version, fetch `https://api.nuget.org/v3/registration5-gz-semver2/<lowercase-package-id>/<version>.json`, follow the selected item's `catalogEntry` link, and read its `packageHash`. Hash the raw `.nupkg` bytes, not extracted files.

```powershell
$expectedHex = [BitConverter]::ToString([Convert]::FromBase64String($packageHash)).Replace('-', '')
$actualHex = (Get-FileHash -LiteralPath $packagePath -Algorithm SHA512).Hash
if ($actualHex -ine $expectedHex) { throw 'The package does not match the NuGet registration SHA-512.' }
```

On mismatch or unavailable registration metadata, do not extract or publish the package. Preserve the expected and actual hashes and failure evidence. Use only a same-version GitHub asset with a matching `.sha512` sidecar as fallback; otherwise stop.

## Verify Before Extraction

Treat `.nupkg` as ZIP content. Before extraction, verify:

- package ID, exact version, RID, SHA-512, and root nuspec identity
- `tools/<rid>/runtime.json` product `loom`, version, RID, `loom` apphost, docs root, and guide path
- the expected `loom.exe` (Windows) or `loom` (Unix-like) apphost and complete English guide tree
- archive size, entry sizes, duplicate paths, path traversal, and unexpected files

Reject any mismatch or unsafe archive. Extract the verified package to an external per-run directory; set executable permission on Unix when required. `runtime.json` records package identity and is not a launch descriptor.

## Guide First

Directly run the selected apphost with `--guide` on Windows or Unix after extraction. This is the first runtime operation. For the Rust package, use the matching Rust apphost; for .NET package, use its self-contained apphost. No shared-host DLL launch is used.

Accept only a successful JSON result with the exact expected version, absolute `docs_root` and `guide_path`, a guide path contained by the docs root, and readable files. Failed stderr is not guide evidence. If acquisition, verification, extraction, startup, or guide validation fails, stop and retain failed evidence.

After the guide gate, use the same extracted apphost for `loom agent` and `loom skill` schema/demo generation, compile, run, and resume. Standalone questions use only top-level `loom ask`. A command failure after apphost startup is a command failure, not a package or implementation fallback. Do not switch RID, version, workflow copy, implementation, or package source after dispatch.
