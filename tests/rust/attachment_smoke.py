#!/usr/bin/env python3
"""Exercise native Ask file/audio upload, validation and receipt rechecks."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from tempfile import TemporaryDirectory


from runtime_smoke import ask_property_json, response_json

def call(binary: Path, root: Path, *args: str, expect_success: bool = True) -> dict:
    env = dict(os.environ, TECHNE_LOOM_ASK_STORE_ROOT=str(root))
    result = subprocess.run([str(binary), *args], env={**env, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True, timeout=15)
    blocked = result.returncode == 3
    if blocked and response_json(result).get("status") != "blocked":
        raise AssertionError(f"exit 3 lacked blocked response: {result.stdout}")
    if ((result.returncode == 0 or blocked) != expect_success):
        raise AssertionError(f"{args}: {result.stderr}")
    if args and args[0] == "ask":
        frame_type = "result" if result.returncode == 0 else "error"
        return ask_property_json(result, expected_type=frame_type, action=args[1] if frame_type == "result" else None)
    return response_json(result) if result.stdout.strip() else {}


def post(url: str, headers: dict[str, str], body: bytes) -> tuple[int, bytes]:
    request = urllib.request.Request(url, data=body, headers=headers, method="POST")
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def make_workflow(root: Path, contract: dict, version: str, label: str) -> Path:
    path = root / f"{label}.json"
    workflow = {
        "instanceId": f"workflow.{label}", "caseId": f"case.{label}", "runId": f"run.{label}",
        "runtimeBinding": "rust-so", "runtimeVersion": version,
        "expressionBinding": {"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1","requiredExpressionCapabilities":[],"compileFeedbackContract":"detailedCompileFeedbackV1"},
        "startNodeId":"start", "currentNodeId":"start", "endNodeId":"end", "status":"readyToStart", "context":{}, "history":[], "activeWaitGroups":[],
        "nodes": {
            "start":{"$kind":"state","id":"start","name":"Start","groups":[{"id":"ask-group","strategy":"firstPass","transitionIds":["ask"]}]},
            "ask":{"$kind":"command","id":"ask","name":"Collect attachment","stepKind":"askUser","command":{"kind":"tool","name":"attachment-smoke","parameters":{"requiredInputs":["answer"]}},"userInput":contract,"guardExpression":{"kind":"predicate","source":"return (true) == true","resultType":"bool"},"passExpression":{"kind":"predicate","source":"return (true) == true","resultType":"bool"},"targetNodeId":"end","outputPath":"answer"},
            "end":{"$kind":"state","id":"end","name":"End","groups":[]},
        },
    }
    path.write_text(json.dumps(workflow), encoding="utf-8")
    return path


def start_workflow(binary: Path, store: Path, workflow: Path) -> dict:
    call(binary, store, "skill", "compile", "--workflow-file", str(workflow))
    payload = call(binary, store, "skill", "run", "--workflow-file", str(workflow), "--operation-id", "attachment-run")
    ask = payload.get("ask") or {}
    if not ask.get("askId") or not ask.get("url"):
        raise AssertionError(f"workflow Ask was not launched: {payload}")
    return ask


def endpoint_session(url: str) -> tuple[str, str, str]:
    parsed = urllib.parse.urlsplit(url)
    origin = f"{parsed.scheme}://{parsed.netloc}"
    pairing = urllib.parse.parse_qs(parsed.fragment)["pair"][0]
    status, body = post(origin + "/api/session", {"Origin":origin,"Content-Type":"application/json"}, json.dumps({"pairingCode":pairing}).encode())
    if status != 200:
        raise AssertionError(f"pairing failed: {status} {body!r}")
    return origin, json.loads(body)["token"], pairing


def upload(origin: str, token: str, question_id: str, name: str, media_type: str, data: bytes) -> str:
    status, body = post(origin + "/api/attachments/" + question_id, {"Origin":origin,"Authorization":f"Bearer {token}","X-Ask-Generation":"0","X-File-Name":name,"Content-Type":media_type}, data)
    if status != 201:
        raise AssertionError(f"attachment upload failed: {status} {body!r}")
    return json.loads(body)["attachmentId"]


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("Usage: attachment_smoke.py /absolute/path/to/loom")
    binary = Path(sys.argv[1]).resolve()
    with TemporaryDirectory(prefix="loom-ask-attachment-") as temp:
        root = Path(temp)
        contract_path = root / "contract.json"
        contract_path.write_text(json.dumps({"version": 1, "questionGroups": [{"id": "g", "title": "Files", "questions": [
            {"id": "file.q", "context": "c", "intent": "i", "prompt": "Choose a file", "type": "file", "required": True, "constraints": {"maxAttachmentBytes": 64, "allowedMediaTypes": ["text/plain"]}},
            {"id": "audio.q", "context": "c", "intent": "i", "prompt": "Audio or text", "type": "audio", "required": True, "constraints": {"maxAttachmentBytes": 64, "allowedMediaTypes": ["audio/*"]}},
        ]}] }), encoding="utf-8")
        started = call(binary, root, "ask", "start", "--contract-file", str(contract_path))["payload"]
        if started.get("action") != "start" or not all(started.get(key) for key in ("askId", "url", "expiresAtUtc")):
            raise AssertionError(f"invalid AO Ask start payload: {started!r}")
        parsed = urllib.parse.urlsplit(started["url"]); origin = f"{parsed.scheme}://{parsed.netloc}"
        pair = urllib.parse.parse_qs(parsed.fragment)["pair"][0]
        status, payload = post(origin + "/api/session", {"Origin": origin, "Content-Type": "application/json"}, json.dumps({"pairingCode": pair}).encode())
        assert status == 200, payload
        token = json.loads(payload)["token"]
        auth = {"Origin": origin, "Authorization": f"Bearer {token}", "X-Ask-Generation": "0"}
        status, _ = post(origin + "/api/attachments/file.q", auth | {"Content-Type": "text/plain", "X-File-Name": "hello.txt"}, b"hello attachment")
        assert status == 201, status
        uploaded = json.loads(_)
        attachment_id = uploaded["attachmentId"]
        download = urllib.request.Request(origin + "/api/attachments/" + attachment_id, headers={"Authorization": f"Bearer {token}"})
        with urllib.request.urlopen(download, timeout=5) as response:
            assert response.status == 200 and response.read() == b"hello attachment"
        status, _ = post(origin + "/api/attachments/audio.q", auth | {"Content-Type": "text/plain", "X-File-Name": "bad.txt"}, b"not audio")
        assert status == 422, status
        status, _ = post(origin + "/api/attachments/file.q", auth | {"Content-Type": "image/png", "X-File-Name": "bad.png"}, b"not allowed")
        assert status == 422, status
        status, _ = post(origin + "/api/attachments/audio.q", auth | {"Content-Type": "audio/wav", "X-File-Name": "clip.wav"}, b"RIFF\0\0\0\0WAVE")
        assert status == 201, status
        audio_id = json.loads(_)["attachmentId"]
        submission = {"expectedGeneration": 0, "operationId": "attachment-smoke", "answers": {"file.q": {"attachmentIds": [attachment_id]}, "audio.q": {"attachmentIds": [audio_id]}}}
        status, payload = post(origin + "/api/submit", auth | {"Content-Type": "application/json"}, json.dumps(submission).encode())
        assert status == 200, payload
        receipt = json.loads(payload)
        assert len(receipt["answers"][0]["attachments"]) == 1
        result = call(binary, root, "ask", "result", "--ask-id", started["askId"])
        assert result["payload"]["result"]["submitted"]
        stored = root / started["askId"] / "attachments" / attachment_id
        assert stored.read_bytes() == b"hello attachment"
        stored.write_bytes(b"tampered")
        env = dict(os.environ, TECHNE_LOOM_ASK_STORE_ROOT=str(root))
        tampered = subprocess.run([str(binary), "ask", "result", "--ask-id", started["askId"]], env={**env, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True)
        tampered_frame = ask_property_json(tampered, expected_type="error")
        assert tampered.returncode == 2 and "attachment integrity" in json.dumps(tampered_frame["payload"]).lower(), tampered.stdout

        version_payload = call(binary, root, "--version")
        version = version_payload.get("version") or version_payload.get("runtimeVersion")
        store = root
        workflow_contract = {"version":1,"questionGroups":[{"id":"g.workflow","title":"Workflow file","questions":[
            {"id":"file.workflow","context":"A workflow attachment.","intent":"Retain one uploaded file.","prompt":"Upload a text file.","contextPath":"answer","type":"file","required":True,"constraints":{"maxAttachmentBytes":64,"allowedMediaTypes":["text/plain"]}}
        ]}]}
        offline_submission = lambda ask_id, attachment_id: {"schemaVersion":1,"askId":ask_id,"expectedGeneration":0,"operationId":"offline-attachment-1","answers":{"file.workflow":{"value":None,"freeText":None,"skipped":False,"attachmentIds":[attachment_id]}}}

        # First exercise the actual offline import path with an attachment. A tampered
        # upload must leave both the workflow and Ask state untouched; restored bytes
        # then import successfully and become part of the persisted receipt.
        workflow_a = make_workflow(root, workflow_contract, version, "offline-attachment-a")
        ask_a = start_workflow(binary, store, workflow_a)
        origin_a, token_a, _ = endpoint_session(ask_a["url"])
        attachment_a = upload(origin_a, token_a, "file.workflow", "offline.txt", "text/plain", b"offline attachment")
        state_a = store / ask_a["askId"] / "state.json"
        attachment_path_a = store / ask_a["askId"] / "attachments" / attachment_a
        before_workflow_a = workflow_a.read_bytes()
        before_state_a = state_a.read_bytes()
        offline_file_a = root / "offline-attachment-a-submission.json"
        offline_file_a.write_text(json.dumps(offline_submission(ask_a["askId"], attachment_a)), encoding="utf-8")
        attachment_path_a.write_bytes(b"tampered attachment")
        call(binary, store, "skill", "resume", "--workflow-file", str(workflow_a), "--offline-submission-file", str(offline_file_a), expect_success=False)
        assert workflow_a.read_bytes() == before_workflow_a and state_a.read_bytes() == before_state_a
        attachment_path_a.write_bytes(b"offline attachment")
        resumed_a = call(binary, store, "skill", "resume", "--workflow-file", str(workflow_a), "--offline-submission-file", str(offline_file_a))
        assert resumed_a.get("status") == "completed", resumed_a
        receipt_a = json.loads(state_a.read_text(encoding="utf-8"))["receipt"]
        assert receipt_a["answers"][0]["attachments"][0]["attachmentId"] == attachment_a

        # A valid online receipt remains workflow-owned until the owner resumes it.
        # The offline importer must reject the receipt after its referenced bytes change.
        workflow_b = make_workflow(root, workflow_contract, version, "offline-attachment-b")
        ask_b = start_workflow(binary, store, workflow_b)
        origin_b, token_b, _ = endpoint_session(ask_b["url"])
        attachment_b = upload(origin_b, token_b, "file.workflow", "receipt.txt", "text/plain", b"receipt attachment")
        state_b = store / ask_b["askId"] / "state.json"
        attachment_path_b = store / ask_b["askId"] / "attachments" / attachment_b
        answers_b = offline_submission(ask_b["askId"], attachment_b)["answers"]
        status, body = post(origin_b + "/api/submit", {"Origin":origin_b,"Authorization":f"Bearer {token_b}","Content-Type":"application/json"}, json.dumps({"expectedGeneration":0,"operationId":"offline-attachment-1","answers":answers_b}).encode())
        assert status == 200, body
        before_workflow_b = workflow_b.read_bytes()
        offline_file_b = root / "offline-attachment-b-submission.json"
        offline_file_b.write_text(json.dumps(offline_submission(ask_b["askId"], attachment_b)), encoding="utf-8")
        valid_b = attachment_path_b.read_bytes()
        attachment_path_b.write_bytes(b"changed after receipt")
        call(binary, store, "skill", "resume", "--workflow-file", str(workflow_b), "--offline-submission-file", str(offline_file_b), expect_success=False)
        assert workflow_b.read_bytes() == before_workflow_b
        attachment_path_b.write_bytes(valid_b)
        resumed_b = call(binary, store, "skill", "resume", "--workflow-file", str(workflow_b), "--offline-submission-file", str(offline_file_b))
        assert resumed_b.get("status") == "completed", resumed_b
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
