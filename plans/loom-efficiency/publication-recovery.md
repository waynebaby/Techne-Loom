# B08 · Partial publication recovery

The development workflow validates and freezes the candidate before publishing.
`PublicationResume.py` is the offline decision tool. `PublicationGate.py` obtains
read-only NuGet observations in the publishing job using the existing no-redirect
client. Neither script accepts a publishing credential or uploads packages.

## Verified branch candidate

[Run 52446480559](https://github.com/waynebaby/Techne-Loom/actions/runs/52446480559/job/162244288744)
verified the 17-package `0.5.16-beta` candidate for commit
`9f5d7bc5c1b1103e9dc86d473dfd5fbe76d21805`. The downloaded
[package evidence](https://github.com/waynebaby/Techne-Loom/actions/runs/52446480559/artifacts/18114335869)
matched the uploaded ZIP digest. The manifest digest was independently recomputed
as `a8c70e55d9e400d3a0eee32e877a160d71d229781c0b65d0acfcd2afc05e71cc`.
The package inventory and frozen manifest contained the same 17 filenames.
The run did not upload packages to NuGet. The figures are compressed NuGet
package sizes in MiB, rounded to two decimals. Actions artifacts expire.

| RID | .NET | Rust |
|---|---:|---:|
| linux-arm64 | 35.55 | 1.08 |
| linux-x64 | 36.96 | 1.12 |
| linux-musl-arm64 | 35.56 | 1.17 |
| linux-musl-x64 | 36.96 | 1.22 |
| osx-arm64 | 35.15 | 1.00 |
| osx-x64 | 37.27 | 1.06 |
| win-arm64 | 35.74 | 0.88 |
| win-x64 | 36.89 | 0.94 |

The separate no-RID Abstractions SDK was 0.16 MiB.

## Beta execution

The read-only version job provides one exact version. Full .NET tests run in parallel
with the reusable RID matrix. Each .NET verification job opens its matching
`candidate-pair-<rid>`, including the shared Lua engine. The no-RID SDK is produced
only on linux-x64. The eight .NET checks and SDK consumer are separate visible gates.
The candidate report contains 17 rows with source, RID, version, size and SHA-512 check.
The stable workflow is unchanged.

Retry the failed publication job within the original workflow run while the
candidate artifacts remain available. The manifest, prior upload decisions and
attempted filenames must match. An interrupted upload whose package cannot yet
be found remains pending. Missing attempt evidence cannot authorize uploads.
A known unsubmitted package needs two 404 observations. Only these packages enter
`missing.txt`. The job records each filename before calling NuGet and stops at the
first failure. There is no duplicate-skip mode. A fully published candidate needs
no new NuGet login. Each NuGet download must match its own catalog SHA-512 and
the original archive members apart from the repository signature. After all
17 pass, the GitHub mirror is downloaded, validated against its sidecars and
compared with the original candidate. The summary records preflight, push,
visibility and refresh times for executed stages.

The branch tests use offline fixtures and the read-only candidate CI. They never
publish packages or request publishing credentials. Production release latencies,
live partially accepted versions and deployment environments remain unmeasured.

## Prepare a frozen candidate manifest

Use the exact local candidate directory and full commit id that produced the
packages. `RustCandidate.validate` checks the complete eight .NET runtime, eight
Rust runtime, and Abstractions SDK closure, package identities, versions,
sidecars, metadata, and required files. The extra license checks require .NET
and SDK nuspecs to declare `MIT` with `https://licenses.nuget.org/MIT`, as verified
by packing the SDK locally with .NET 9. Rust nuspecs use file-based `LICENSE` with
`https://aka.ms/deprecateLicenseUrl`. The root and RID licenses must match the
repository `LICENSE`. Rust packing converts CRLF to LF before writing both
entries. The validator compares their bytes to the same canonical license and
keeps strict package hashes. A Windows checkout must not introduce a content
difference when a Linux runner verifies the candidate.

```sh
python scripts/PublicationResume.py prepare --packages-dir p --version 0.5.16-beta --commit <full-commit> --output-file c.json
```

The command refuses a non-exact version, a short commit id, missing or extra
packages, duplicate identities, invalid sidecars, version drift, or license
metadata mismatch. The output is created once and contains 17 package rows with
RID, filename, size, and SHA-512. Its own SHA-256 binds the row set. Keep this
file beside the original candidate package directory and candidate artifact.

## Record observed source states

Prepare one observation for every exact package ID. Evidence files are local
JSON records and must carry their own SHA-256. Every observation includes the
exact package ID, version, state, and UTC `observed_at`. The `observations-file`
is an array; `evidence_file` paths resolve under `--evidence-root` unless given
as absolute paths.

Accepted packages need a provider-specific authoritative hash and an evidence
record that attests the same package ID/version, source, hash, and candidate
content check. For NuGet, `package_hash` is the exact version registration's
`packageHash`; `download_sha512` must match it. `content_matches_candidate`
must be true only after checking the downloaded package's logical contents
against the frozen candidate, allowing only the NuGet signature envelope. For a
GitHub release asset, both hash fields must equal the candidate sidecar hash
from that same release's package index. The tool checks these assertions and
the evidence digest; the evidence producer remains responsible for performing
the source-specific byte and content verification.

Only `confirmed_missing` can make a package eligible for recovery. It requires
an exact-version NuGet registration 404 and flat-container package 404, plus
attempt evidence that the upload was never submitted or was rejected before
acceptance. A 404 after a possibly accepted upload is `pending`, because NuGet
indexing can lag. `pending`, `conflict`, an identity/version mismatch, missing
evidence, duplicate observations, or any unobserved package blocks recovery.

```json
{
  "package_id": "Techne.Loom.Runtime.linux-x64",
  "version": "0.5.16-beta",
  "state": "confirmed_missing",
  "provider": "nuget",
  "registration_status": 404,
  "package_status": 404,
  "attempt_state": "never_submitted",
  "observed_at": "2026-12-29T01:00:00Z",
  "evidence_file": "linux-x64-404.json",
  "evidence_sha256": "<sha256-of-evidence-json>"
}
```

The referenced evidence JSON repeats the package ID, exact version, state,
provider, both 404 observations, and attempt state. This makes the decision
manifest independently auditable and prevents a general failed request from
being mislabeled as a safe retry.

## Classify before resuming

```sh
python scripts/PublicationResume.py decide --candidate-manifest c.json --observations-file o.json --evidence-root e --output-file d.json
```

The result is one of:

- `complete`: all 17 exact packages are accepted and verified.
- `ready_to_resume`: every other package is accepted and at least one package
  is confirmed missing. Only `recoverable_package_ids` may be considered for a
  later authorized upload.
- `blocked`: an item is pending indexing, conflicting, unobserved, duplicated,
  out of closure, or does not have valid evidence. `recoverable_package_ids` is
  empty even if another item was confirmed missing.

Before each actual upload, the publisher must repeat the authoritative package
and registration lookup for that exact ID/version, re-read the frozen manifest,
and stop if state changed. This script never authorizes credentials or performs
that upload. After NuGet accepts a package, validate downloaded bytes against
the NuGet registration hash and verify the accepted logical content against the
candidate. For GitHub, validate against the exact adjacent `.nupkg.sha512` from
the selected release index; do not compare GitHub bytes to a NuGet-signed file.

## B08 failure matrix and rollback

A separate offline integration pass exercised the unmodified closure validator
with all 17 fixture packages. A Windows-style CRLF input was packed and the
manifest frozen against an LF checkout. The package root was copied to a new
location. The probe recorded nine attempts with only eight visible and required
a blocked decision. Once the ninth appeared, exactly eight names were eligible.
Simulated signing added a signature member and a new catalog hash. The final
download check accepted all 17 and produced an empty upload list. The run never
contacted a publishing service.

| Interruption | Recovery decision | Required evidence |
|---|---|---|
| Before first package | Resume only IDs proven never submitted and absent from both exact NuGet endpoints | Frozen candidate manifest and 17 observations |
| After a middle package | Keep accepted IDs; leave index lag pending; retry confirmed missing items only | Per-package outcome, catalog hash, download hash, timestamp |
| After last package, before synchronization | Verify all exact versions are downloadable before updating release surfaces | 17 accepted rows and source-specific hashes |
| Index lag or timeout after submit | Block as pending; do not infer absence from a failed request or re-upload | Exact upload attempt record and later registry observation |
| Existing ID/version with different content | Block as conflict and preserve candidate and source evidence | Registry identity, source hash, and content comparison diagnostic |
| Candidate RID/version/license mismatch | Reject during prepare; create no decision manifest | Local package validation diagnostics |

Rollback means stop further uploads, preserve candidate files and manifests,
record already accepted package IDs, and restore the previous publish dependency
graph. Do not republish accepted immutable package versions and do not sync
release metadata until all exact packages are available and verified. No B08
timing is claimed: this task is an offline state classifier, not a publish
benchmark.
