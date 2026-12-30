"""Time independent SO wait groups on disposable workflows using real MCP tools."""
from __future__ import annotations

import argparse
import copy
import json
from pathlib import Path
import os
import subprocess
import time

import mcp_parallel_probe as probe
from mcp_parallel_probe import fanout_smoke


def build(app: Path, root: Path, version: str, count: int) -> Path:
    """Expand the existing two-branch fixture before the new instance starts."""
    path = fanout_smoke.build(app, root, version, strategy="whenAllPass", cancel=True)
    workflow = fanout_smoke.state(path)
    prototype = workflow["nodes"].pop("a")
    del workflow["nodes"]["b"]
    fields, ids = [], []
    for index in range(count):
        name = f"group{index}"
        branch = copy.deepcopy(prototype)
        branch.update(id=name, name=name, outputPath="out." + name)
        branch["command"].update(name="tool-" + name, parameters={"requiredInputs": ["ok"], "outputBindings": {}})
        workflow["nodes"][name] = branch
        ids.append(name)
        for suffix, kind in (("", "object"), (".ok", "boolean")):
            fields.append(dict(path="out." + name + suffix, type=kind, nullable=True, owner="agent", description=name))
    workflow["nodes"]["start"]["groups"][0]["transitionIds"] = ids
    path.write_text(json.dumps(workflow), encoding="utf-8")
    (root / "contract.json").write_text(json.dumps({"context_fields": {"fields": fields}}), encoding="utf-8")
    return path


def measure(app: Path, version: str, root: Path, count: int, mode: str) -> dict:
    root.mkdir()
    path = build(app, root, version, count)
    session = probe.connect(app, root)
    try:
        result, _ = probe.tool(session, "run_workflow", "begin", workflow_file=str(path))
        if result.get("isError"):
            raise ValueError(f"run failed for {mode}")
        group, entries = probe.active_entries(path, count)
        calls = []
        # Measure from the same established wait. Every mode rereads disk before every write.
        start = time.perf_counter()
        for index, entry in enumerate(entries):
            if mode == "cold":
                session.close()
                session = probe.connect(app, root)
            if not index or mode != "group":
                remaining = {item["waitId"] for item in entries[index:]}
                inspection = probe.inspect_and_check(session, path, group, remaining, f"read-{index}")
                calls.append({"kind": "inspect", **inspection["request"]})
            current_group, current = probe.active_entries(path, count - index)
            if current_group != group or entry["waitId"] not in {item["waitId"] for item in current}:
                raise ValueError("refusing to submit to a stale wait")
            target = root / f"result-{index}.json"
            proposal = {"transition_id": entry["transitionId"], "wait_id": entry["waitId"], "payload": {"ok": True}}
            target.write_text(json.dumps(proposal), encoding="utf-8")
            result, timing = probe.tool(session, "resume_workflow", f"submit-{index}",
                                        workflow_file=str(path), result_file=str(target))
            if result.get("isError"):
                raise ValueError(f"submission {index} failed in {mode}")
            calls.append({"kind": "resume", "operation_id": f"submit-{index}", "wait_id": entry["waitId"], **timing})
        final = fanout_smoke.state(path)
        if final["status"] != "succeeded" or len(final["operationLedger"]) != count + 1:
            raise ValueError("expected one run and one successful operation per item")
        return {"items": count, "mode": mode, "elapsed_ms": (time.perf_counter() - start) * 1000,
                "final_bytes": path.stat().st_size, "tool_count": len(calls), "calls": calls}
    finally:
        session.close()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apphost", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--counts", type=int, choices=(2, 10, 100), nargs="+", default=[10, 100])
    args = parser.parse_args()
    app = args.apphost.resolve(strict=True)
    identity = json.loads(subprocess.check_output([app, "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, timeout=15))
    if identity.get("implementation") != "rust":
        parser.error("the generated fixture requires the Rust SO host")
    root = args.artifacts.resolve()
    root.mkdir(parents=True, exist_ok=False)
    for count in dict.fromkeys(args.counts):
        for mode in ("group", "serial", "cold"):
            folder = root / f"n{count}-{mode}"
            row = measure(app, identity["version"], folder, count, mode)
            row["host"] = identity
            (folder / "measurements.json").write_text(json.dumps(row, indent=2) + "\n", encoding="utf-8")
            print(count, mode, row["tool_count"], round(row["elapsed_ms"], 2), row["final_bytes"], flush=True)


if __name__ == "__main__":
    main()
