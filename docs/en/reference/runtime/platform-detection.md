# Platform Detection Steps

[中文](../../../zh-cn/reference/runtime/platform-detection.md)

This contract applies to the unified Loom runtime and the skills that acquire it. Each self-contained runtime package contains the same `loom` apphost for exactly one supported RID.

## Version And Package Scope

Use the exact version from the owning skill's checked-in lock or version block. Direct callers choose a channel from the package indexes. Never resolve `latest`, use a version range, or substitute a neighboring version.

The stable NuGet release set contains eight .NET `Techne.Loom.Runtime.<rid>` packages plus one no-RID `Techne.Loom.Abstractions` contract SDK at the same exact version and channel. Beta releases may also contain `Techne.Loom.Runtime.Rust.<rid>` packages. AO and SO remain independent modules behind `loom agent` and `loom skill`; they do not have separate CLI routes or release versions.

## Implementation Selection

From a repository checkout, use the single runtime resolver:

```bash
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --implementation dotnet
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --workflow-file ./existing-workflow.json
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --mcp skill
```

The resolver returns an apphost path for normal invocation and MCP configuration JSON when `--mcp agent` or `--mcp skill` is supplied. `--rid` is optional when the helper can identify one supported host RID. `--feed`, `--cache`, and `--offline` select a local package feed, cache directory, and offline mode.

With `--implementation auto`, stable versions select .NET. Beta versions prefer the exact-version Rust package. The helper may select the same-version .NET package only after confirming that the Rust package is absent for that RID. A timeout, redirect, hash mismatch, unsafe archive, invalid guide, or startup failure is not confirmation of absence and must not trigger fallback.

A candidate command uses `loom agent <command> ...` or `loom skill <command> ...`. Normal output is framed as `<ao_property>` or `<so_property>` containing JSON with `type`, `payload`, and the shared outer timestamp key `timestampUtc`. Both modules use PascalCase `current_step_kind` values such as `WaitResume`. `status` returns exit code 0 even when waiting; `run` and `resume` return 3 at an external wait boundary; failures return 2. Error frames include a `diagnostic` object with `code`, `field`, `expected`, and `actual`. `--output-format rust-v1` requests the unwrapped Rust JSON compatibility response for legacy consumers; it does not mark the candidate as released or change workflow state. Treat this as a candidate interface until a matching package index identifies the exact version and RID as published.

For the beta Lua 5.4 SO templates, `python3 scripts/StartLoomSkill.py <skill> <external-workflow.json>` reads the skill lock and selects the matching template. Add `--version <version>` only with a trusted local `--feed DIR`; `--offline` and `--cache DIR` are also supported. The helper compiles the external workflow copy and runs it to its initial boundary. Resume that same file using the same implementation. The output must be a fresh file outside the skill directory named `<ownerSkillSlug>--<purpose>.json` (for example, `loom-plan-execution--trial.json`).

Use `--implementation dotnet` for C# Build/Edit templates and legacy C# workflows. Existing workflow files and recorded sessions remain pinned to their stored runtime binding. Pass `--workflow-file` when resolving an existing workflow so the helper preserves that identity. Do not copy a paused session to a different implementation or rewrite its binding.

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

A downloaded NuGet package must match the Base64 `packageHash` from the exact registration catalog entry. A same-version GitHub Release asset is allowed only as a fallback and only when its matching `.nupkg.sha512` sidecar verifies. Use the exact filename; never float the version. Use this checkout resolver as the single implementation selector; do not add a second resolver or let an integrity or startup failure select another implementation.

### NuGet SHA-512 Troubleshooting

For the exact package ID and version, fetch `https://api.nuget.org/v3/registration5-semver1/<lowercase-package-id>/<version>.json`, follow the selected item's `catalogEntry` link, and read its `packageHash`. Hash the raw `.nupkg` bytes, not extracted files.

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
