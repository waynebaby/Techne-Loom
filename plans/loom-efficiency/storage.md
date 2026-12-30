# R7 · B06 storage measurements and decision

[效率计划](../loom-efficiency-plan.md) · [测量方法](measurement.md)

## Archived real-run inventory

The historical `compare_subtitle.py` artifact `18104674036` contains the
`subtitle/` comparison output for the .NET and Rust Linux x64 hosts. The input
archive SHA-256 was
`bc7c0feb5d8461482acf013bf89c92f1d0fa77ab80fc6eb0b3158548def82c06`. The probe
reads ZIP members without extracting or modifying the archive. It excludes
lock files and reports real retained files separately from local synthetic
replays.

| Host | Retained files | Retained bytes | Canonical `run.json` | Operations ledger | Event files | Other JSON inputs |
|---|---:|---:|---:|---:|---:|---:|
| .NET | 94 | 1,174,467 | 28,076 | 115,961 | 5,700 | 5,654 |
| Rust | 101 | 1,886,473 | 145,925 | embedded in `run.json` | 4,256 | 5,507 |

Audit files by group:

| Host / file group | Count | Bytes | Distinct contents | Finding |
|---|---:|---:|---:|---|
| .NET `workflow.analysis.json` | 16 | 264,864 | 1 | Every archived copy has the same SHA-256 |
| .NET `workflow.dataflow.json` | 16 | 144,624 | 1 | Every archived copy has the same SHA-256 |
| .NET `workflow.html` | 16 | 112,348 | 12 | 8 files repeat existing content |
| .NET `workflow.json` | 16 | 402,515 | 15 | 2 files share content; snapshots otherwise vary |
| .NET `workflow.mermaid.md` | 16 | 94,725 | 12 | 8 files repeat existing content |
| Rust `workflow.analysis.json` | 16 | 296,320 | 1 | Every archived copy has the same SHA-256 |
| Rust `workflow.dataflow.json` | 16 | 143,888 | 1 | Every archived copy has the same SHA-256 |
| Rust `workflow.html` | 16 | 43,679 | 4 | 14 files repeat existing content |
| Rust `workflow.json` | 16 | 1,213,157 | 15 | 2 files share content; snapshots otherwise vary |
| Rust `workflow.mermaid.md` | 16 | 29,008 | 1 | Every archived copy has the same SHA-256 |

The two completely repeated derived groups total 409,488 B for .NET and
440,208 B for Rust. They are 40.2% and 25.4% of their respective retained audit
bytes. This archive proves duplicate retained content and file counts. It does
not record how often a file was opened, serialized, written, flushed, or
recovered, so these totals are not write-amplification measurements.

## Synthetic replay and recovery probe

`storage_probe.py` uses the archived JSON contents as fixtures and measures
1, 10, 100, and 1,000 local writes. The derived-file comparison writes regular
copies, then a content-addressed blob plus one per-step reference, then
materializes and digest-checks the references as ordinary files. It checks each
logical path at readback time, validates SHA-256, requires one link per file,
and confirms the input archive digest did not change. Scratch data lives in a
temporary directory; use a RAM-backed scratch path when the machine has little
disk space:

```sh
python plans/loom-efficiency/storage_probe.py --artifacts a.zip --output-file r.json --scratch-root /dev/shm
```

The 1/10/100/1,000 counts are synthetic stress sizes, not counts from a Loom
execution. The 1,000-write results on this Linux x64 host were:

| Host / group | Direct bytes | Direct serialize / write / fsync | Reuse commit bytes | Reuse serialize / write / fsync | Recovery bytes | Recovery write / fsync / total | Peak direct / reuse memory |
|---|---:|---:|---:|---:|---:|---:|---:|
| .NET analysis | 11,135,000 | 1,804.6 / 21.5 / 5.68 ms | 167,135 | 96.8 / 25.9 / 3.00 ms | 11,135,000 | 12.7 / 1.05 / 250.1 ms | 34,716 / 22,376 B |
| .NET dataflow | 6,471,000 | 1,114.1 / 55.7 / 10.41 ms | 161,471 | 44.7 / 17.8 / 3.10 ms | 6,471,000 | 6.2 / 1.61 / 197.7 ms | 20,724 / 13,048 B |
| Rust analysis | 12,467,000 | 1,365.7 / 21.0 / 2.84 ms | 168,467 | 38.6 / 12.6 / 1.91 ms | 12,467,000 | 4.3 / 0.57 / 180.6 ms | 38,712 / 25,040 B |
| Rust dataflow | 6,443,000 | 705.0 / 14.2 / 1.47 ms | 161,443 | 66.6 / 6.5 / 1.39 ms | 6,443,000 | 5.3 / 0.48 / 217.4 ms | 20,636 / 12,992 B |

The reused commit phase also fsyncs 1,001 files (one blob and 1,000 references);
recovery fsyncs 1,000 materialized files. Direct mode fsyncs 1,000 files. Commit
bytes fall because a reference replaces each full derived copy, but recovery
writes the full contents again. Logical paths do not exist before recovery, so
an existing audit consumer that opens those paths directly cannot use the
reference store without a resolver or materialization step. Measurements use
`/dev/shm`; filesystem and device latency differ from production storage.

Canonical workflow snapshots were measured separately and were never deduped.
The probe serialized one archived `run.json` 1, 10, 100, and 1,000 times and
wrote each result as a separate snapshot. At 1,000 writes, .NET serialized
19,849,000 B in 3,492.99 ms, wrote 19,849,000 B in 27.98 ms, fsynced in 3.13
ms, and peaked at 60,624 B. Rust serialized 103,805,000 B in 6,184.40 ms,
wrote 103,805,000 B in 48.94 ms, fsynced in 5.05 ms, and peaked at 312,716 B.
Those repeats are a stress microbenchmark;
they are not observed per-run time or a reason to change the authoritative
instance format.

## Decision and rollback

Keep per-step audit files and canonical workflow storage unchanged. The
archive confirms enough repeated derived bytes to justify the isolated reuse
prototype, but the prototype does not preserve direct path visibility until it
materializes files, and that recovery writes every original byte again. It also
adds references, hashes, and an extra fsync per group. No real-run instrumentation
shows that storage latency is a material part of user wait time. Therefore R7.2
does not advance to production reuse, and R7.4 does not advance to checkpoints
or incremental encoding. The synthetic state rewrites show serialization and
write costs can be measured; they do not establish the cost of the nine
historical operations or the benefit of a new state contract.

Rollback is to discard the scratch blob/reference experiment and keep the
original candidate files, manifests, workflow state, event log, and ledger.
There is no production migration to reverse. Any later proposal for a state
checkpoint must first define a versioned format, old-version reader, exact
export from the canonical instance, interrupted-write recovery, and tested
fallback before changing persistence.
