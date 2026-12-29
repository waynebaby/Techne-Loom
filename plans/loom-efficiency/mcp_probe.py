"""Measure real MCP stdio startup, handshake, discovery and reused-session requests."""
from __future__ import annotations

import argparse
import json
import statistics
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from LoomMcpSession import McpSession  # noqa: E402


def observe(apphost: Path, module: str, *, cold_samples: int, reused_requests: int) -> dict:
    cold = []
    for sample in range(cold_samples):
        with McpSession.start(apphost, module) as session:
            initialized = session.initialize()
            tools = session.discover()
            cold.append({"sample": sample + 1, "process_start_ms": session.startup_ms,
                         "initialize_ms": session.measurements[0]["latency_ms"],
                         "discovery_ms": session.measurements[1]["latency_ms"],
                         "total_cold_ms": session.startup_ms + sum(row["latency_ms"] for row in session.measurements),
                         "tool_count": len(tools), "tool_names": sorted(tool["name"] for tool in tools),
                         "server_info": initialized.get("serverInfo"), "stderr": "".join(session._stderr)})
    with McpSession.start(apphost, module) as session:
        session.initialize()
        session.discover()
        reused = []
        for index in range(reused_requests):
            method = "ping" if index % 2 == 0 else "tools/list"
            response = session.request(method, {})
            if response.error:
                raise ValueError(f"reused MCP request failed: {response.error}")
            reused.append({"sequence": index + 1, "method": method, "request_id": response.request_id,
                           "latency_ms": response.latency_ms})
        reused_ids = [row["request_id"] for row in session.measurements]
        if reused_ids != list(range(1, len(reused_ids) + 1)):
            raise ValueError("MCP request IDs were not unique and ordered on a reused process")
        if session.process.poll() is not None:
            raise ValueError("MCP session exited during reused requests")
        reused_session = {"process_start_ms": session.startup_ms, "requests": reused,
                          "request_count_including_setup": len(session.measurements),
                          "stderr": "".join(session._stderr)}
    tool_names = cold[0]["tool_names"]
    if any(row["tool_names"] != tool_names for row in cold):
        raise ValueError("tool discovery changed between cold sessions")
    relevant = [name for name in tool_names if any(token in name for token in
                ("inspect_workflow", "list_workflow_artifacts", "get_workflow_status", "resume_workflow"))]
    return {"module": module, "apphost": str(apphost), "cold_samples": cold,
            "reused_session": reused_session,
            "cold_total_median_ms": statistics.median(row["total_cold_ms"] for row in cold),
            "reused_request_median_ms": statistics.median(row["latency_ms"] for row in reused),
            "discovered_tool_names": tool_names, "wait_inspection_and_resume_tools": relevant,
            "batch_workflow_calls": "not run; no live confirmed independent wait group was supplied",
            "model_usage": "not involved"}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apphost", type=Path, required=True)
    parser.add_argument("--module", choices=("skill", "agent"), default="skill")
    parser.add_argument("--cold-samples", type=int, default=3)
    parser.add_argument("--reused-requests", type=int, default=10)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.cold_samples <= 20 or not 1 <= args.reused_requests <= 100:
        parser.error("sample counts must be between 1 and 20 cold, and 1 and 100 reused requests")
    apphost = args.apphost.resolve(strict=True)
    report = observe(apphost, args.module, cold_samples=args.cold_samples, reused_requests=args.reused_requests)
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
