#!/usr/bin/env python3
"""Minimal output-contract regression distilled from published SubtitleExtractslator execution."""
from __future__ import annotations

import json
import re
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any


# Each row preserves the published operation's step kind, output path, and
# canonical projection contract. Values are sanitized test data, not business assets.
TRANSITIONS = (
    ("normalize_request", "subagentCall", "normalized_request", "state.ensure_cli_runtime",
     ("result", "run_id", "input_extension", "mux_requested"),
     {"normalized_request": "$result", "input_extension": "$payload:input_extension", "mux_requested": "$payload:mux_requested"}, "object"),
    ("ensure_cli_runtime", "subagentCall", "runtime_host", "state.read_localpaths",
     ("result",), {"runtime_host": "$result"}, "object"),
    ("read_localpaths", "subagentCall", "localpaths_memory", "state.group_translation_input",
     ("result",), {"localpaths_memory": "$result"}, "object"),
    ("group_translation_input", "subagentCall", "translation_groups", "state.update_translation_memory",
     ("result",), {"translation_groups": "$result"}, "object"),
    ("update_translation_memory", "subagentCall", "translation_memory", "state.model_translate",
     ("result",), {"translation_memory": "$result"}, "object"),
    ("model_translate", "modelThink", "translated_groups", "state.merge_translation",
     ("result",), {"translated_groups": "$result"}, "object"),
    ("merge_translation", "subagentCall", "final_subtitle_path", "state.emit_single_summary",
     ("result",), {"final_subtitle_path": "$result"}, "string"),
    ("emit_single_summary", "subagentCall", "run_summary_path", "state.done",
     ("result",), {"run_summary_path": "$result"}, "string"),
)

RESULTS: tuple[dict[str, Any], ...] = (
    {"result": {"evidence": "normalize_request.json"}, "input_extension": ".srt", "mux_requested": False},
    {"result": {"evidence": "ensure_cli_runtime.json"}},
    {"result": {"evidence": "read_localpaths.json"}},
    {"result": {"evidence": "group_translation_input.json"}},
    {"result": {"evidence": "update_translation_memory.json"}},
    {"result": {"evidence": "model_translate.json"}},
    {"result": "translated.zh.srt"},
    {"result": "summary.json"},
)

FIELD_TYPES = {
    "normalized_request": "object",
    "runtime_host": "object",
    "localpaths_memory": "object",
    "translation_groups": "object",
    "translation_memory": "object",
    "translated_groups": "object",
    "final_subtitle_path": "string",
    "run_summary_path": "string",
    "input_extension": "string",
    "mux_requested": "boolean",
    "run_id": "string",
}


def context_contract() -> dict[str, Any]:
    fields = [
        {
            "path": path,
            "type": field_type,
            "nullable": False,
            "owner": "runtime" if path == "run_id" else "agent",
        }
        for path, field_type in FIELD_TYPES.items()
    ]
    fields.extend(
        {"path": f"{path}.evidence", "type": "string", "nullable": False, "owner": "agent"}
        for path, field_type in FIELD_TYPES.items()
        if field_type == "object"
    )
    return {"context_fields": {"fields": fields}}

def frames(output: str) -> list[dict[str, Any]]:
    parsed: list[dict[str, Any]] = []
    for body in re.findall(r"<so_property>\s*(.*?)\s*</so_property>", output, re.DOTALL):
        value = json.loads(body)
        if not isinstance(value, dict) or not isinstance(value.get("type"), str):
            raise AssertionError(f"invalid SO property frame: {body!r}")
        parsed.append(value)
    if not parsed:
        raise AssertionError(f"no SO property frame in output: {output!r}")
    return parsed


def invoke(apphost: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run([str(apphost), *args], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True, timeout=30, check=False)


def workflow(root: Path, version: str) -> dict[str, Any]:
    nodes: dict[str, Any] = {}
    states = ["state.start", *(row[3] for row in TRANSITIONS)]
    state_names = ["Start", "Ensure CLI runtime", "Read local paths", "Group translation input",
                   "Update translation memory", "Model translate", "Merge translation", "Emit summary", "Done"]
    transitions = [f"transition.{row[0]}" for row in TRANSITIONS]
    for index, state_id in enumerate(states):
        groups = [] if index == len(states) - 1 else [{"id": f"group-{index}", "strategy": "firstPass", "transitionIds": [transitions[index]]}]
        nodes[state_id] = {"$kind": "state", "id": state_id, "name": state_names[index], "groups": groups}
    for name, step_kind, output_path, target, required, bindings, _ in TRANSITIONS:
        nodes[f"transition.{name}"] = {
            "$kind": "command", "id": f"transition.{name}", "name": f"Published transition {name}",
            "stepKind": step_kind, "command": {"kind": "tool", "name": f"published.{name}", "parameters": {
                "requiredInputs": list(required), "resumeOutputKey": "result", "projectionMode": "canonical",
                "outputBindings": bindings,
            }},
            "targetNodeId": target, "outputPath": output_path,
            "guardExpression": {"kind": "predicate", "source": "return (true) == true", "resultType": "bool"},
            "passExpression": {"kind": "predicate", "source": "return (true) == true", "resultType": "bool"},
        }
    return {
        "instanceId": "published", "caseId": "subtitle-extractslator", "runId": "published",
        "runtimeBinding": "rust-so", "runtimeVersion": version,
        "expressionBinding": {"language": "lua", "languageVersion": "5.4", "contractId": "loom.expression.lua",
                              "contractVersion": "1", "requiredExpressionCapabilities": [],
                              "compileFeedbackContract": "detailedCompileFeedbackV1"},
        "contractBinding": {"path": "contract.json", "format": "json", "assetRootPath": str(root)},
        "startNodeId": "state.start", "currentNodeId": "state.start", "endNodeId": "state.done",
        "status": "readyToStart", "context": {"run_id": "published"}, "history": [],
        "activeWaitGroups": [], "nodes": nodes,
    }


APPHOST: Path | None = None


class SubtitleCliOutputTests(unittest.TestCase):
    apphost: Path

    @classmethod
    def setUpClass(cls) -> None:
        if APPHOST is None:
            raise unittest.SkipTest("usage: subtitle_smoke.py <loom-apphost>")
        cls.apphost = APPHOST.resolve(strict=True)

    def test_packaged_guide_and_lua_authoring_receipts(self) -> None:
        guide = json.loads(invoke(self.apphost, "--guide").stdout)
        self.assertEqual(guide["implementation"], "rust")
        docs = Path(guide["docs_root"]).resolve(strict=True)
        contracts = Path(guide["contract_docs_root"]).resolve(strict=True)
        self.assertTrue(contracts.is_relative_to(docs))
        for key in ("guide_path", "contract_index_path", "builder_template_path"):
            path = Path(guide[key]).resolve(strict=True)
            self.assertTrue(path.is_relative_to(docs if key == "guide_path" else contracts))
            self.assertTrue(path.read_text(encoding="utf-8").strip())
        with tempfile.TemporaryDirectory(prefix="loom-srt-builder-") as temporary:
            root = Path(temporary)
            graph = workflow(root, guide["version"])
            (root / "contract.json").write_text(json.dumps(context_contract()), encoding="utf-8")
            data = root / "input.json"
            data.write_text(json.dumps({"graph": graph, "instance": "published",
                                       "scriptBinding": {"language": "lua", "languageVersion": "5.4"}}), encoding="utf-8")
            for mode in ("build", "edit"):
                output = root / f"{mode}.json"
                base = root / "build.json" if mode == "edit" else None
                proc = invoke(self.apphost, "skill", "--workflow-script", "--mode", mode,
                              "--script-file", guide["builder_template_path"], "--input-file", str(data),
                              "--output-file", str(output), "--audit-output", str(root / "audit"),
                              *(["--base-workflow-file", str(base)] if base else []))
                self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
                receipt = json.loads(proc.stdout)
                self.assertEqual(receipt["status"], "succeeded")
                self.assertEqual(receipt["mode"], mode)
                self.assertEqual(receipt["entry_point"], mode.title())
                self.assertEqual(receipt["runtime_binding"], "rust-so")
                self.assertEqual(receipt["base_workflow_file"], str(base) if base else None)
                self.assertEqual(receipt["model_validation"], "passed")
                self.assertEqual(receipt["compile_validation"], "passed")
                self.assertIsNone(receipt["verification"])
                self.assertEqual(Path(receipt["output_file"]), output)
                self.assertEqual(Path(receipt["input_file"]), data)
                self.assertEqual(receipt["script_file"], guide["builder_template_path"])
                artifacts = receipt["audit_artifacts"]
                self.assertEqual(artifacts["step_directory"], receipt["compile_audit_path"])
                self.assertEqual(artifacts["action"], "script-built" if mode == "build" else "script-edited")
                self.assertEqual(json.loads(Path(artifacts["workflow_backup_file"]).read_bytes()),
                                 json.loads(output.read_bytes()))

    def test_eight_transition_output_contract_and_replay(self) -> None:
        version_result = invoke(self.apphost, "--version")
        self.assertEqual(version_result.returncode, 0, version_result.stderr)
        version = json.loads(version_result.stdout)["version"]
        with tempfile.TemporaryDirectory(prefix="loom-subtitle-output-") as temporary:
            root = Path(temporary)
            contract = context_contract()
            contract_path = root / "contract.json"
            contract_path.write_text(json.dumps(contract), encoding="utf-8")
            workflow_path = root / "run.json"
            workflow_path.write_text(json.dumps(workflow(root, version), indent=2) + "\n", encoding="utf-8")
            audit_root = root / "audit"

            compiled = invoke(self.apphost, "skill", "compile", "--workflow-file", str(workflow_path))
            self.assertEqual(compiled.returncode, 0, compiled.stderr + compiled.stdout)
            compile_payload = json.loads(compiled.stdout)
            self.assertEqual(compile_payload.get("status"), "succeeded")
            backup = Path(compile_payload["workflow_json_file"])
            self.assertEqual(backup.stat().st_size, compile_payload["workflow_json_bytes"])
            self.assertEqual(backup.parent, Path(compile_payload["compile_audit_path"]))
            self.assertEqual(json.loads(backup.read_bytes()), json.loads(workflow_path.read_bytes()))
            legacy = invoke(self.apphost, "skill", "compile", "--workflow-file", str(workflow_path),
                            "--output-format", "rust-v1")
            self.assertEqual(json.loads(legacy.stdout), {"activeWaitGroups": [], "currentNodeId": "state.start",
                                                        "status": "readyToStart", "workflow_file": str(workflow_path)})

            context_path = root / "context.json"
            context_path.write_text(json.dumps({"request_kind": "single", "mode": "cli", "target_language": "zh"}), encoding="utf-8")
            run_args = ("skill", "run", "--workflow-file", str(workflow_path), "--context-file", str(context_path),
                        "--operation-id", "start", "--audit-output", str(audit_root))
            started = invoke(self.apphost, *run_args)
            self.assertEqual(started.returncode, 3, started.stderr + started.stdout)
            start_frames = frames(started.stdout)
            self.assertEqual([frame["type"] for frame in start_frames], ["boundary"])
            self.assertEqual(start_frames[-1]["payload"]["status"], "blocked")
            self.assertEqual(start_frames[-1]["payload"]["current_step_kind"], "SubagentCall")
            self.assertIn("result", start_frames[-1]["payload"]["required_inputs"])
            state_after_start = workflow_path.read_bytes()
            replayed_run = invoke(self.apphost, *run_args)
            self.assertEqual(replayed_run.returncode, 3, replayed_run.stderr + replayed_run.stdout)
            self.assertEqual([frame["type"] for frame in frames(replayed_run.stdout)], ["boundary"])
            self.assertEqual(workflow_path.read_bytes(), state_after_start, "run replay changed persisted workflow")

            self.assertEqual(replayed_run.stdout, started.stdout)
            handoff = start_frames[0]["payload"]
            event_path = Path(str(workflow_path) + ".events.jsonl")
            for index, ((name, step_kind, output_path, _target, _required, bindings, output_type), result) in enumerate(zip(TRANSITIONS, RESULTS)):
                self.assertEqual(handoff["current_step_kind"], step_kind[0].upper() + step_kind[1:])
                self.assertEqual(handoff["required_inputs"], list(_required))
                self.assertTrue(handoff["can_resume"])
                self.assertFalse(handoff["fresh_instance_required"])
                self.assertEqual(handoff["projection_contract"], {
                    "required_inputs": list(_required), "resume_output_key": "result",
                    "projection_mode": "canonical", "output_path": output_path})
                self.assertEqual({f["path"]: f["type"] for f in handoff["context_fields"]}[output_path], output_type)
                self.assertEqual(Path(handoff["event_log_file"]), event_path)
                event = json.loads(event_path.read_bytes().splitlines()[-1])
                self.assertEqual(event["transition_id"], f"transition.{name}")
                entry = dict(transitionId=event["transition_id"], waitId=event["wait_id"])
                resume_payload = dict(result)
                if isinstance(resume_payload.get("result"), dict):
                    self.assertEqual(output_type, "object")
                else:
                    self.assertEqual(output_type, "string")
                resume_path = root / f"result-{index}.json"
                resume_path.write_text(json.dumps({"transition_id": entry["transitionId"], "wait_id": entry["waitId"],
                                                   "payload": resume_payload}), encoding="utf-8")

                if index == 0:
                    before = workflow_path.read_bytes()
                    bad = root / "bad.json"
                    bad.write_text(json.dumps({"transition_id": entry["transitionId"], "wait_id": entry["waitId"],
                                               "payload": {"result": False}}), encoding="utf-8")
                    rejected = invoke(self.apphost, "skill", "resume", "--workflow-file", str(workflow_path),
                                      "--result-file", str(bad), "--operation-id", "reject-wrong-boolean")
                    self.assertEqual(rejected.returncode, 2, rejected.stderr + rejected.stdout)
                    rejection_frames = frames(rejected.stdout)
                    self.assertEqual([frame["type"] for frame in rejection_frames], ["error"])
                    error = frames(rejected.stdout)[0]["payload"]
                    self.assertEqual(error["status"], "failed")
                    self.assertIn("does not match JSON type 'object'", error["message"])
                    self.assertIn("normalized_request", error["message"])
                    self.assertTrue(error["can_resume"])
                    self.assertFalse(error["fresh_instance_required"])
                    self.assertEqual(workflow_path.read_bytes(), before, "rejected boolean result mutated workflow")

                args = ("skill", "resume", "--workflow-file", str(workflow_path), "--result-file", str(resume_path),
                        "--operation-id", f"resume-{index}", "--audit-output", str(audit_root))
                resumed = invoke(self.apphost, *args)
                is_final = index == len(TRANSITIONS) - 1
                self.assertEqual(resumed.returncode, 0 if is_final else 3, resumed.stderr + resumed.stdout)
                actual_frames = frames(resumed.stdout)
                handoff = actual_frames[-1]["payload"]
                self.assertEqual(handoff["current_node_id"], _target)
                self.assertEqual(handoff["status"], "completed" if is_final else "blocked")
                expected_types = ["progress", "result"] if is_final else ["boundary"]
                self.assertEqual([frame["type"] for frame in actual_frames], expected_types)
                self.assertEqual(actual_frames[-1]["payload"]["status"], "completed" if is_final else "blocked")

                if index == 0:
                    after_first_resume = workflow_path.read_bytes()
                    replay = invoke(self.apphost, *args)
                    self.assertEqual(replay.returncode, 3, replay.stderr + replay.stdout)
                    self.assertEqual([frame["type"] for frame in frames(replay.stdout)], ["boundary"])
                    self.assertEqual(workflow_path.read_bytes(), after_first_resume, "resume replay changed workflow")

            self.assertEqual(handoff["context"]["final_subtitle_path"], "translated.zh.srt")
            self.assertEqual(handoff["context"]["run_summary_path"], "summary.json")
            self.assertTrue(handoff["fresh_instance_required"])
            self.assertFalse(handoff["can_resume"])
            final = json.loads(workflow_path.read_text(encoding="utf-8"))
            self.assertEqual(final["status"], "succeeded")
            self.assertEqual(final["currentNodeId"], "state.done")
            self.assertEqual(final["context"]["final_subtitle_path"], "translated.zh.srt")
            final_bytes = workflow_path.read_bytes()
            final_replay = invoke(self.apphost, "skill", "resume", "--workflow-file", str(workflow_path),
                                  "--result-file", str(root / "result-7.json"), "--operation-id", "resume-7",
                                  "--audit-output", str(audit_root))
            self.assertEqual(final_replay.returncode, 0, final_replay.stderr + final_replay.stdout)
            self.assertEqual([frame["type"] for frame in frames(final_replay.stdout)], ["progress", "result"])
            self.assertEqual(workflow_path.read_bytes(), final_bytes, "completed resume replay changed workflow")
            events = [json.loads(line) for line in event_path.read_text(encoding="utf-8").splitlines() if line.strip()]
            execution = [event for event in events if event.get("event_type") == "execution"]
            self.assertEqual([event["operation_id"] for event in execution], ["start", *(f"resume-{i}" for i in range(8))])
            for event in execution:
                self.assertEqual(event["instance_id"], "published")
                self.assertEqual(event["case_id"], "subtitle-extractslator")
                self.assertEqual(event["run_id"], "published")
                self.assertEqual(Path(event["workflow_file"]).resolve(), workflow_path.resolve())


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: subtitle_smoke.py <loom-apphost>")
    APPHOST = Path(sys.argv[1])
    unittest.main(argv=[sys.argv[0]])
