# R6 MCP session and bounded wait-group experiment

This slice adds a reusable JSON-RPC stdio client and bounded serial submission helper. It keeps the published one-item MCP tools and uses one writer. The client preserves each request ID, method, response bytes, and latency on one live process.

## Real connection probe

Run once per binary and module from the repository root. Keep reports outside source directories.

```bash
~/.venv/bin/python plans/loom-efficiency/mcp_probe.py --apphost /absolute/path/to/loom --module skill --report /tmp/loom-skill-mcp.json
~/.venv/bin/python plans/loom-efficiency/mcp_probe.py --apphost /absolute/path/to/loom --module agent --report /tmp/loom-agent-mcp.json
```

The probe launches three fresh stdio processes by default and measures process startup, `initialize`, and `tools/list` separately. It then measures ten ordered `ping` and `tools/list` requests on one reused session. It records the discovered tool names, relevant wait-inspection/status/resume tools, ordered request IDs, and server stderr. Use the same host, platform, and apphost provenance when comparing .NET and Rust. These observations measure protocol/connection overhead only; they do not imply that workflow runs or model calls are faster.

Use the separate workflow probes below for mutations. Standalone discovery does not read or write workflows.

Three cold starts and ten reused requests per module on the local linux-x64 development builds gave the following medians, in milliseconds. These operations cover process startup, handshake and discovery on a shared machine. They do not predict workflow or model latency.

| Host | Module | Cold total | Reused request |
|---|---|---:|---:|
| .NET | AO | 1479.43 | 1.96 |
| .NET | SO | 870.34 | 0.55 |
| Rust | AO | 27.66 | 0.13 |
| Rust | SO | 15.34 | 0.55 |

## Disposable MCP workflow run/resume

Use this separate probe to verify actual AO and SO MCP run/resume behavior on disposable workflow copies:

```bash
~/.venv/bin/python plans/loom-efficiency/mcp_workflow_probe.py --apphost /absolute/path/to/loom --module both --artifacts /tmp/loom-mcp-e2e
```

For each module it reads the runtime implementation/version from the apphost and checks that the MCP initialize version agrees. It creates one small workflow from the existing paired-workflow fixture and a copied contract, runs it through the existing `*_run_workflow` tool, inspects the current active wait, closes that process, starts a fresh stdio session, re-reads status and the same wait from the authoritative file, and resumes once with a complete result file through `*_resume_workflow`. A final fresh session checks terminal status. All artifact files are under the requested output directory and remain available for inspection. This confirms one serial wait, not parallel batching or B04c scale.

## Parallel wait scheduling probe

The Rust fan-out fixture can exercise real independent waits without touching live workflow data:

```bash
~/.venv/bin/python plans/loom-efficiency/mcp_parallel_probe.py --apphost /absolute/path/to/rust-loom --artifacts artifacts/regression/mcp-parallel-rust
```

It runs two disposable two-entry wait groups. `whenAllPass` submits one result through the existing single-item MCP resume tool, reconnects, verifies the sibling wait remains active, and submits the second. Replaying the same operation ID and result file must return the same semantic result without changing the workflow. `whenAnyResponse` records cancellation for the sibling after the first response; a later sibling result is sent through the existing tool and must leave the completed workflow byte-for-byte unchanged. The observed runtime may return its current terminal status rather than an explicit rejection for that late result, so report this as a no-effect check rather than a rejected-call count.

An observed Rust `0.5.14-beta` run passed both scenarios with two distinct waits in one concurrency group. The first `whenAllPass` submission preserved the sibling wait across a new MCP process, the second completed the workflow, and an identical replay preserved the final bytes. The `whenAnyResponse` winner marked its sibling cancelled, and the late result had no effect. No batch endpoint was introduced.

## Batch helper contract

`scripts/LoomMcpSession.py` exposes `McpSession.inspect_workflow_fragment`, `BatchItem`, `validate_independent_batch`, and `submit_independent_batch`. The bounded fragment helper uses the existing `*_inspect_workflow_fragment` tool; callers can request `/activeWaitGroups` and parse the returned authoritative disk state. Before every MCP submission, each item refreshes its caller-supplied boundary frames and workflow state through `prepare()`. The helper calls `LoomHandoff.preflight` on those current values, verifies the selected module’s existing `*_resume_workflow` tool and result-file/operation identity, then dispatches serially on the reusable connection.

The caller materializes each complete result file before `arguments()` returns. Batch admission is SO-only until AO has a separate policy. It rejects mixed groups, repeated operation/wait/result IDs, overlapping parent/child write paths, dependencies, excessive item counts, and total serialized input bytes over the configured bound. For every item, it compares the prepared workflow with a fresh read of the same `workflow_file`, checks the active wait belongs to the declared concurrency group, verifies boundary and MCP arguments name that file, and requires the parsed result file to type-strictly match the admitted envelope. It rechecks the workflow bytes just before dispatch. A stale or invalid item stops later work. A transport failure is recorded as `uncertain` and is never retried automatically. MCP `isError` and semantic failure statuses stop the remaining items. A caller may stop after the first successful item; remaining items are explicitly `not_processed`. This is scheduling over repeated single-item requests, not a new batch protocol or atomic multi-submit operation.

## Evidence and limits

`scripts/tests/test_loom_mcp_session.py` exercises a synthetic 10-item and 100-item independent group, size and identity guards, stale middle waits, tool errors, first-success cancellation, uncertain transport outcomes, module separation, replay reporting, and one fake stdio process. Synthetic results establish helper behavior only. They do not count as runtime MCP evidence.

Both hosts passed the serial AO and SO reconnect probe. The current Rust development apphost and the installed Rust beta passed the real two-wait probe. A late canceled submission may report the existing terminal success. Always inspect the active wait before writing and the persisted state after an uncertain response. Unknown receipts stop the group. The offline helper rejects file aliases and unbounded input before dispatch.

## B04c · Real Rust MCP group measurements

Run `mcp_scale_probe.py --apphost /absolute/path/to/loom --artifacts /new/temporary/folder` with the shared Python environment. The 10 and 100 waits are generated, mutually independent SO tasks. The host is the installed Rust `0.5.14-beta` executable on Linux x64. This separate experiment invokes its existing tools directly. The CLI-frame preflight helper needs a complete boundary and projection contract, which this MCP response does not contain. The probes do not simulate a model, invoke external roles, or change a real skill.

The interval starts with an established group and ends after verifying terminal state. Cold mode reconnects, initializes, discovers and inspects before each submission. Serial mode keeps a session and inspects for every item. Group mode reads the group once via MCP. All modes reread the authoritative workflow locally before **each** individual write, check remaining identities, and use distinct operation IDs and result files. Counts below exclude initialization, tool discovery and the common initial run.

| Waits | Group calls / ms | Serial calls / ms | Cold calls / ms | Operations / events | History entries |
|---:|---:|---:|---:|---:|---:|
| 10 | 11 / 697.52 | 20 / 1,092.55 | 20 / 873.61 | 11 / 11 | 12 |
| 100 | 101 / 121,462.51 | 200 / 178,242.39 | 200 / 233,979.58 | 101 / 101 | 102 |

Each row is a single local comparison with other work running on the same machine. Every copy reached `succeeded` with the same context across all three modes. The 100-item workflows retained roughly 2.63 MB per final instance, including their operation ledgers. Group reading removed 99 inspection calls at that size. The 10-item serial/cold reversal illustrates timing noise. Do not turn these single runs into a latency guarantee. CI repeats the checks at two and ten items with no timing threshold. Keep single-item writes and opt-in session reuse. The dependent subtitle path remains serial.
