# XO Ask Runtime Dependency

`/loom-ask-user` requires an exact published unified Loom self-contained package and the `loom` apphost, but it does not require a workflow or workflow-owned wait. AO and SO are implementation modules with routes on that apphost. `XO Ask` means the shared ask capability, not a third product or package family.

## Version and Product Selection

- The skill's refreshed Loom runtime version block is the exact shared release-set baseline for the unified runtime package family.
- Detect the host OS, architecture, and Linux libc, then select exactly one supported RID: `win-x64`, `win-arm64`, `linux-x64`, `linux-arm64`, `linux-musl-x64`, `linux-musl-arm64`, `osx-x64`, or `osx-arm64`.
- Resolve the current user's OS temporary directory through a host-native API. Share `<OS-temp>/TechneLoom/runtime-cache/` across Loom agent and skill routes; the exact skill version block and detected RID remain authoritative.
- Reuse only a verified unified Loom runtime generation at that exact version and RID. Its immutable identity is package ID, exact version, RID, and full verified `.nupkg` SHA-512 hex; four hex characters are only an initial directory abbreviation and must extend on collision. Recheck package hash, identity, nuspec, manifest, archive safety, apphost, and guide files before reuse.
- If no valid generation exists, check the standard NuGet global-packages cache as L0. For a supported beta, resolve the exact `Techne.Loom.Runtime.Rust.<rid>` package first; use `Techne.Loom.Runtime.<rid>` only after the exact Rust package is confirmed absent in the selected authoritative source. Apply the acquisition order below to the selected package. AO and SO are routes on the same apphost and do not have separate packages. Never change versions or RIDs, resolve a floating `latest`, or substitute a local/test build as release authority.
- The selected apphost must expose the standalone `ask` entry point before the skill can start an ask. Confirm this from the fresh package's help/guide instead of assuming that an `AskUser` workflow node implies standalone support.

## Beta Runtime Implementation Selection

For a supported beta version, bind one exact version and detected host RID. New CLI and local MCP operations prefer `Techne.Loom.Runtime.Rust.<rid>` only after the exact same-version Rust package is confirmed published in the authoritative source. Fall back to `Techne.Loom.Runtime.<rid>` only when the exact Rust package is confirmed absent there. A source error, timeout, policy denial, redirect, integrity failure, or malformed package is a blocker, not absence; do not fallback around it. Both candidates must pass their own exact identity, RID, manifest, archive safety, apphost, and guide checks.

For a new beta SO workflow, copy the matching `*.lua.json` SO template into the external workflow area, set `runtimeBinding` to `rust-so` and `runtimeVersion` to the exact bound version, and set `contractBinding.assetRootPath` to the absolute owning skill root. Keep the checked-in template unchanged. Run compile/run/resume through that exact selected Rust apphost. Preserve the existing C# JSON template as the .NET fallback and legacy path; its runtime binding stays `dotnet-so`. A workflow copy or recorded session never changes implementations during resume.

Keep workflow session identity pinned. C# scripts and legacy .NET workflow sessions use the exact .NET apphost/version that authored or started them, including all later resumes. Never silently resume or migrate a recorded session with Rust. A new Rust workflow is pinned to its Rust apphost/version. MCP stays optional and must launch the selected apphost through `agent mcp stdio` or `skill mcp stdio`.


Use the installed matching Loom apphost directly: run `loom --version`, `loom --capabilities`, and `loom --guide` before dispatch. Then use `loom agent` or `loom skill`; keep existing workflows pinned to their stored implementation and version.

## Dependency Acquisition Fallback Policy

Use the first available, integrity-checked capability for the exact locked runtime package. Never install a runtime, downloader, or package client solely to acquire it.

| Tier | Capability | Constraints |
|---|---|---|
| L0 | Existing local artifact or cache | Check the shared runtime cache, standard NuGet cache, workspace, configured package cache, and known local paths. Reuse only after exact ID/version/RID and required integrity are verified. |
| L1 | Agent/Host-controlled fetch | Use a controlled fetch for the exact package from its configured primary source. Do not start a downloader subprocess. |
| L2 | Existing `nuget.exe` | Use only if already installed and executable, and only for the exact NuGet package. Do not install `nuget.exe`, .NET Framework, or a .NET SDK. |
| L3 | Existing runtime's native HTTP API | Use an already-installed runtime's in-process HTTP API, such as Node `fetch`, Node `fetch`, or .NET `HttpClient`. Do not invoke a downloader through a subprocess or install a runtime. |
| L4 | Known GitHub MCP release asset | Use only a preconfigured, approved repository, exact release tag and asset, and matching `.sha512` sidecar. Skip this tier if the approved capability is not already exposed; do not register or inspect MCP before the fresh `--guide`. |
| L5 | Other approved Host/MCP source | Use only an already-available, configured source and exact artifact with required integrity evidence. Do not add a required MCP startup gate. |
| L6 | Generic network CLI | Last resort after L0-L5 are unavailable. Require explicit per-operation approval naming the tool, source/host, exact artifact/version, destination, and purpose. |

PowerShell `Invoke-WebRequest`/`Invoke-RestMethod`, `curl`, `gh`, `wget`, BITS tools/cmdlets, and equivalent first- or third-party network CLIs are all L6. Being first-party or preinstalled does not exempt a CLI. The only earlier CLI exception is an already-installed `nuget.exe` at L2. A direct in-process runtime API is L3; a PowerShell web cmdlet is L6. A direct in-process .NET `HttpClient` call from PowerShell is L3.

After any failed request, do not automatically switch transports to repeat the same artifact/source. A nonblocked source may be retried only as an explicit L6 operation after L0-L5 are exhausted and the user approves that exact CLI action. If the source or request is explicitly blocked or denied by network/security policy, stop all attempts to that source through every transport; continue only with an independently configured and approved fallback source, otherwise stop and report the blocker. If the user denies CLI approval, stop and do not switch tools or sources to evade that decision. A user L6 approval does not override host, proxy, Zscaler, EDR, or other security controls and cannot guarantee that an alert will not fire.

### Exact NuGet Acquisition Completion Rule

Downloading a missing exact-version NuGet package is allowed and required for this skill.

- **A local miss is never terminal.** A missing, unreadable, or failed-verification exact unified Loom runtime package or other exact-version NuGet package triggers acquisition. Do not end the ask, skip it, report it as answered, or substitute another version, RID, channel, local/test build, or agent-native form because the package is absent.
- **Runtime program first.** When L0-L2 do not yield the verified package, write a short single-purpose download program file under the run's external output root or OS-temp staging directory, never in source or skill folders, that uses an already-installed runtime's in-process HTTP API: .NET `System.Net.Http.HttpClient` hosted by PowerShell or `dotnet`, Node `fetch`. Run that file as the L3 operation. It requests only the exact registration/catalog metadata and the exact `.nupkg` URL, writes to staging, and installs nothing. On Windows, PowerShell-hosted `HttpClient` is always an available L3 runtime.
- **No direct shell fetch, including retries.** While any installed runtime offers an in-process HTTP API, never invoke `curl`, `wget`, `gh`, BITS, `Invoke-WebRequest`, `Invoke-RestMethod`, or another shell/CLI downloader, not even as an approved L6 retry. For exact NuGet packages this replaces the generic L6-retry route: retry a nonblocked source by re-running the same L3 program against that source, which keeps the same transport. Use an L6 CLI, with per-operation approval, only when no installed runtime offers an in-process HTTP API.
- **Never end without the verified package.** The ask must not complete, be skipped, terminate, return answers, or record a terminal failure until the exact-version package is downloaded and passes its source-specific integrity check. After a nonblocked failure, re-run the L3 program and continue with every independently configured same-version fallback source under its own checksum rule; discard bytes that fail integrity and download them again. If an explicit network/security-policy block or denial, a user denial of a required L6 approval, an exact version not yet published on any approved source, or repeated integrity mismatches prevent progress, never bypass that control: stop attempts only on the blocked source or denied tool, preserve state and evidence in a resumable acquisition-pending pause, ask the user for an approved additional source, credentials, a policy change, or a wait for publication, and then resume acquiring the same exact version. For exact NuGet packages, every generic "stop" or "report the blocker" outcome in the fallback policy means this pause, not the end of the run. Never report the pause as completion, success, or a terminal outcome.
NuGet package integrity remains mandatory at every tier: verify exact ID/version/RID and compare NuGet `.nupkg` bytes only with `packageHash` from the exact registration `catalogEntry` (SHA-512); a separate NuGet `.nupkg.sha512` sidecar is not required. For a GitHub fallback, use only the exact `.nupkg.sha512` link in the selected package index and compare it with the GitHub package bytes. Keep checksum authorities source-specific. Verify nuspec, `runtime.json`, archive size and safe paths, apphost, and English guide files before extraction.

## NuGet-First Source Handling

- Attempt the exact `.nupkg` from the official `api.nuget.org` Flat Container first. Fetch registration/catalog metadata and package bytes with an L3 in-process client configured with automatic redirects disabled. If a NuGet request redirects away from `api.nuget.org` (including to `nuget.azure.cn`), or download, registration/catalog lookup, hash verification, extraction, or package validation fails, treat it as a failed NuGet attempt: do not follow the redirect or probe another NuGet mirror. Never switch transports to retry the same source; after a non-blocked failure, retry only by rerunning the same L3 program.
- Ask once for explicit human approval before using the exact same-version GitHub release asset and sibling `.nupkg.sha512` listed in the selected package index; never default to Allow. Without explicit human approval, including in unattended runs, keep acquisition resumably pending and do not download the asset. If explicitly declined or blocked, keep acquisition resumably pending and never access a blocked or denied source through another transport.
- When GitHub fallback is allowed, verify the package only against the exact index-linked sidecar and allow redirects only to `github.com`, `release-assets.githubusercontent.com`, or `objects.githubusercontent.com`. Keep NuGet and GitHub checksum authorities separate.

## Verify and Start

1. Before extraction, enforce package-size bounds and verify package ID, exact version, RID, nuspec identity, runtime manifest, safe archive paths, and apphost entry point. For NuGet, package bytes must match exact registration `catalogEntry.packageHash` without a separate NuGet sidecar; for GitHub, use the exact index-linked `.nupkg.sha512` and verify it against those GitHub package bytes.
2. Stage and validate any new or repaired generation before atomic publication. Never overwrite a different valid package or mutate files used by a running apphost. Do not add a cache lock, second resolver, fixed checked-in restore script, or launch descriptor.
3. Extract only after all checks pass and invoke the matching self-contained apphost directly.
4. The first runtime operation is a fresh `loom --guide`. Verify the exact version and readable, contained guide path; then inspect the same apphost's help for the top-level standalone `loom ask` commands.
5. Write the complete contract to a disk file, then invoke `loom ask start --contract-file <path>` or `loom ask start --contract-file <path>`. Open only the returned host-approved loopback or explicitly configured route; do not infer it from forwarded headers or expose it through an automatic tunnel.
   Explicitly bring the opened page or window to the foreground so the user can see and interact with it; returning the route or opening a hidden/background page is not a handoff.
   After the visible handoff, provide the exact runtime-returned approved form URL as a clickable Markdown link in the direct conversation with the person who requested it. Do not infer, reconstruct, or alter the URL.
   Explain that the link contains a one-use pairing code and works only before successful pairing; it cannot reopen the session after the code is consumed. If the form closes afterward, start a new ask session rather than claiming the old link will work.
   If visible foreground display cannot be confirmed, keep the ask session active, do not call `loom ask wait`, and report the browser-visibility blocker. Keep the link out of progress messages, logs, and audit output.
6. After the visible handoff and providing the recovery link, query `loom ask result --ask-id <id>` or `loom ask result --ask-id <id>` by the returned ask ID. Return status, typed answers, and receipt without workflow projection or resume.

## NuGet SHA-512 Troubleshooting

- Confirm the exact package ID and version, then obtain `https://api.nuget.org/v3/registration5-semver1/<lowercase-package-id>/<version>.json` through an available L1-L3 capability or a specifically approved L6 operation. Follow the selected registration item's `catalogEntry` link and read `packageHash` from that exact catalog record. The value is Base64-encoded SHA-512; hash the `.nupkg` bytes, not extracted files.
- The following local calculation verifies a file already acquired; it does not authorize or perform a download:

```powershell
$expectedHex = [BitConverter]::ToString([Convert]::FromBase64String($packageHash)).Replace('-', '')
$actualHex = (Get-FileHash -LiteralPath $packagePath -Algorithm SHA512).Hash
if ($actualHex -ine $expectedHex) { throw 'The package does not match the NuGet registration SHA-512.' }
```

- On NuGet hash mismatch or unavailable registration metadata, do not extract or publish the NuGet package; preserve its identity, source URL, expected and actual hashes, and failure reason. A GitHub fallback is allowed only as an independently configured same-version L4 source whose exact `.nupkg.sha512` link is published in the selected package index and whose value matches the GitHub package bytes. Do not require a NuGet sidecar or treat the GitHub checksum as NuGet evidence. If NuGet was blocked or denied, never retry that source through another transport.

## Relationship to Workflow Nodes

The workflow `AskUser` node is a separate consumer of XO Ask. Its adapter supplies workflow-specific identity and answer projection (`contextPath`, `requiredInputs`, SO `validation.declaredUserOwnedFields`) and asks the owning product runtime to resume its canonical workflow copy. None of those fields or operations are required by `/loom-ask-user` standalone sessions.

## Standalone Entry Point Check

Standalone `ask` support is version-specific. Confirm the selected exact published Loom apphost's fresh help exposes `loom ask start` and `loom ask result`; also verify `loom ask wait` when the caller needs to wait for a submission. If a required command is absent, report the exact runtime limitation; do not create a workflow wait as an undocumented substitute.

Do not add a second resolver, a skill-owned package lock, a per-skill/workspace cache, or cache state outside the shared OS-temp root. Package paths and extraction locations are transient for the current run.

## Reading CLI output

For machine reads of Loom stdout, set `LOOM_NO_COMPAT_HINT=1` on the child process before `--guide`, identity checks, workflow frames, Ask or progress commands. This also works with older pinned sessions. On supporting hosts, `loom --no-compat-hint <command>` is equivalent. Ordinary CLI output starts with the required Skills + Designer version and a link to update the full skill. MCP stdio is unchanged.
