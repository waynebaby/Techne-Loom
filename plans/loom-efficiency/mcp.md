# R6 MCP session and bounded wait-group experiment

This slice adds a reusable JSON-RPC stdio client and bounded serial submission helper. It keeps the published one-item MCP tools and uses one writer. The client preserves each request ID, method, response bytes, and latency on one live process.

## Real connection probe

Run once per binary and module from the repository root. Keep reports outside source directories.

```bash
~/.venv/bin/python plans/loom-efficiency/mcp_probe.py --apphost /absolute/path/to/loom --module skill --report /tmp/loom-skill-mcp.json
~/.venv/bin/python plans/loom-efficiency/mcp_probe.py --apphost /absolute/path/to/loom --module agent --report /tmp/loom-agent-mcp.json
```

The probe launches three fresh stdio processes by default and measures process startup, `initialize`, and `tools/list` separately. It then measures ten ordered `ping` and `tools/list` requests on one reused session. It records the discovered tool names, relevant wait-inspection/status/resume tools, ordered request IDs, and server stderr. Use the same host, platform, and apphost provenance when comparing .NET and Rust. These observations measure protocol/connection overhead only; they do not imply that workflow runs or model calls are faster.

The probe deliberately does not call a workflow tool: it has no supplied, currently waiting workflow copy or confirmed independent wait group. A future real batch probe must begin from an authorized disposable B04c workflow and preserve its identity and files.

## Disposable MCP workflow run/resume

Use this separate probe to verify actual AO and SO MCP run/resume behavior on disposable workflow copies:

```bash
~/.venv/bin/python plans/loom-efficiency/mcp_workflow_probe.py --apphost /absolute/path/to/loom --module both --artifacts /tmp/loom-mcp-e2e
```

For each module it reads the runtime implementation/version from the apphost and checks that the MCP initialize version agrees. It creates one small workflow from the existing paired-workflow fixture and a copied contract, runs it through the existing `*_run_workflow` tool, inspects the current active wait, closes that process, starts a fresh stdio session, re-reads status and the same wait from the authoritative file, and resumes once with a complete result file through `*_resume_workflow`. A final fresh session checks terminal status. All artifact files are under the requested output directory and remain available for inspection. This confirms one serial wait, not parallel batching or B04c scale.

## Batch helper contract

`scripts/LoomMcpSession.py` exposes `McpSession.inspect_workflow_fragment`, `BatchItem`, `validate_independent_batch`, and `submit_independent_batch`. The bounded fragment helper uses the existing `*_inspect_workflow_fragment` tool; callers can request `/activeWaitGroups` and parse the returned authoritative disk state. Before every MCP submission, each item refreshes its caller-supplied boundary frames and workflow state through `prepare()`. The helper calls `LoomHandoff.preflight` on those current values, verifies the selected module’s existing `*_resume_workflow` tool and result-file/operation identity, then dispatches serially on the reusable connection.

The caller materializes each complete result file before `arguments()` returns. Batch admission is SO-only until AO has a separate policy. It rejects mixed groups, repeated operation/wait/result IDs, overlapping parent/child write paths, dependencies, excessive item counts, and total serialized input bytes over the configured bound. For every item, it compares the prepared workflow with a fresh read of the same `workflow_file`, checks the active wait belongs to the declared concurrency group, verifies boundary and MCP arguments name that file, and requires the parsed result file to type-strictly match the admitted envelope. It rechecks the workflow bytes just before dispatch. A stale or invalid item stops later work. A transport failure is recorded as `uncertain` and is never retried automatically. MCP `isError` and semantic failure statuses stop the remaining items. A caller may stop after the first successful item; remaining items are explicitly `not_processed`. This is scheduling over repeated single-item requests, not a new batch protocol or atomic multi-submit operation.

## Evidence and limits

`scripts/tests/test_loom_mcp_session.py` exercises a synthetic 10-item and 100-item independent group, size and identity guards, stale middle waits, tool errors, first-success cancellation, uncertain transport outcomes, module separation, replay reporting, and one fake stdio process. Synthetic results establish helper behavior only. They do not count as runtime MCP evidence.

No actual B04c parallel workflow or independent group was supplied for this slice. The disposable probe can verify one real run/resume and cross-process state re-read, but does not establish parallel batch throughput. Therefore R6.2 and R6.3 remain unmeasured against either executable. R6.4's cancellation and failure cases are covered at the helper level; late-response and duplicate-result behavior still need a disposable parallel workflow probe. Do not reuse a workflow mutation or retry an uncertain tool dispatch without first reading its current disk state.
