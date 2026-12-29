"""Instrumentation and safe, opt-in subtitle model-view experiments.

Measurements describe observed host work. Candidate prompt views are byte
comparisons only until a real model handoff is recorded by the host.
"""
from __future__ import annotations

import json
import re
import time
from pathlib import Path
from typing import Any, Iterable

SOURCE_SRT = """1
00:00:01,000 --> 00:00:02,000
The starship Atlas is ready.

2
00:00:02,500 --> 00:00:04,000
Atlas, prepare for launch.
"""
FIXED_TRANSLATIONS = {
    "The starship Atlas is ready.": "星舰阿特拉斯已准备就绪。",
    "Atlas, prepare for launch.": "阿特拉斯，准备发射。",
}
GLOSSARY = {"Atlas": "阿特拉斯"}


def parse_srt(text: str) -> list[tuple[str, str]]:
    blocks = [block.strip().splitlines() for block in text.strip().split("\n\n") if block.strip()]
    cues: list[tuple[str, str]] = []
    for expected_number, block in enumerate(blocks, start=1):
        if len(block) < 3 or block[0].strip() != str(expected_number) or " --> " not in block[1]:
            raise ValueError(f"invalid SRT cue {expected_number}")
        cues.append((block[1].strip(), "\n".join(block[2:])))
    return cues


def render_fixed_translation(source_text: str) -> str:
    cues = parse_srt(source_text)
    translated = []
    for number, (timestamp, line) in enumerate(cues, start=1):
        if line not in FIXED_TRANSLATIONS:
            raise ValueError(f"no fixed translation for source cue {number}")
        translated.extend((str(number), timestamp, FIXED_TRANSLATIONS[line], ""))
    return "\n".join(translated).rstrip() + "\n"


def validate_srt_translation(source_text: str, translated_text: str) -> dict[str, Any]:
    source, translated = parse_srt(source_text), parse_srt(translated_text)
    if len(source) != 2 or len(translated) != len(source):
        raise ValueError("expected exactly two translated cues")
    for index, ((source_time, source_line), (translated_time, translated_line)) in enumerate(zip(source, translated), start=1):
        if source_time != translated_time:
            raise ValueError(f"cue {index} timecode changed")
        if FIXED_TRANSLATIONS.get(source_line) != translated_line:
            raise ValueError(f"cue {index} translation differs from fixed expected text")
        for term, translation in GLOSSARY.items():
            if term in source_line and translated_line.count(translation) != source_line.count(term):
                raise ValueError(f"cue {index} glossary term '{term}' is missing or repeated")
    return {"cue_count": len(source), "timecodes_preserved": True, "fixed_translation_matches": True,
            "terminology_matches": True, "quality_claim": "synthetic deterministic fixture only"}


def compact_bytes(value: Any) -> int:
    return len(json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))


def parse_frames(stdout: bytes) -> list[dict[str, Any]]:
    text = stdout.decode("utf-8", errors="replace")
    result = []
    for body in re.findall(r"<so_property>\s*(.*?)\s*</so_property>", text, re.DOTALL):
        try:
            value = json.loads(body)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict):
            result.append(value)
    return result


def file_snapshot(paths: Iterable[Path]) -> dict[str, dict[str, Any]]:
    snapshot: dict[str, dict[str, Any]] = {}
    for path in paths:
        try:
            stat = path.stat()
        except OSError:
            snapshot[str(path)] = {"exists": False, "bytes": 0}
        else:
            if path.is_dir():
                descendants = [item for item in path.rglob("*") if item.is_file()]
                snapshot[str(path)] = {"exists": True, "file_count": len(descendants),
                                       "bytes": sum(item.stat().st_size for item in descendants)}
            else:
                snapshot[str(path)] = {"exists": True, "file_count": 1, "bytes": stat.st_size}
    return snapshot


def operation_record(*, host: str, operation_id: str, category: str, command: list[str],
                     exit_code: int, elapsed_ns: int, stdout: bytes, stderr: bytes,
                     files_before: dict[str, dict[str, Any]], files_after: dict[str, dict[str, Any]],
                     actions: list[dict[str, Any]] | None = None) -> dict[str, Any]:
    frames = parse_frames(stdout)
    return {
        "host": host, "operation_id": operation_id, "category": category,
        "command": command, "exit_code": exit_code, "latency_ms": elapsed_ns / 1_000_000,
        "stdout_bytes": len(stdout), "stderr_bytes": len(stderr),
        "frame_types": [frame.get("type") for frame in frames],
        "frame_bytes": [compact_bytes(frame) for frame in frames],
        "frame_count": len(frames), "files_before": files_before, "files_after": files_after,
        "actions": list(actions or []),
        "model_input": {"observed": False, "bytes": None, "tokens": None, "source": None},
    }


def action(name: str, reason: str, *, source: str | None = None, bytes_read: int | None = None) -> dict[str, Any]:
    return {"action": name, "reason": reason, "source": source, "bytes": bytes_read}


def short_audit_model_view(frames: list[dict[str, Any]]) -> tuple[list[dict[str, Any]], str | None]:
    """Shorten only fully recognized audit maps; return a reason for full fallback."""
    allowed = {"action", "analysis_file", "compile_feedback_file", "dataflow_file", "html_file",
               "mermaid_delivery", "mermaid_file", "output_root", "sequence", "step_directory",
               "summary_file", "workflow_backup_file", "workflow_id"}
    candidate = json.loads(json.dumps(frames))
    for frame in candidate:
        if frame.get("type") == "error":
            return frames, "error frame requires full diagnostic"
        payload = frame.get("payload")
        if not isinstance(payload, dict):
            return frames, "unrecognized payload shape"
        if (payload.get("context_field_warnings") or payload.get("ask_user_endpoints")
                or payload.get("current_step_kind") in ("askUser", "humanApproval")
                or frame.get("type") not in ("progress", "boundary", "result")):
            return frames, "warning or approval needs full evidence"
        audit = payload.get("audit_artifacts")
        if audit is None:
            continue
        if not isinstance(audit, dict) or not {"workflow_id", "action", "sequence", "step_directory"}.issubset(audit) or set(audit) - allowed:
            return frames, "audit contains unrecognized evidence fields"
        payload["audit_artifacts"] = {key: audit[key] for key in ("workflow_id", "action", "sequence", "step_directory")}
    return candidate, None


def staged_material_view(materials: dict[str, str], *, boundary: str, role_contract: str,
                         approval: str, stage: list[str], required: list[str] | None = None,
                         references: list[str] | None = None) -> tuple[dict[str, str], str | None]:
    """Select a stage only when boundaries, role, approval and references resolve."""
    needed = list(dict.fromkeys([boundary, role_contract, approval, *(required or []), *stage, *(references or [])]))
    missing = [key for key in needed if not materials.get(key, "").strip()]
    if missing:
        return materials, "missing required or referenced material: " + ", ".join(missing)
    return {key: materials[key] for key in needed}, None


def aggregate_operations(operations: list[dict[str, Any]]) -> dict[str, Any]:
    groups: dict[str, list[dict[str, Any]]] = {}
    for row in operations:
        groups.setdefault(row["category"], []).append(row)
    return {
        category: {
            "operation_count": len(rows),
            "elapsed_ms": round(sum(row["latency_ms"] for row in rows), 3),
            "stdout_bytes": sum(row["stdout_bytes"] for row in rows),
            "stderr_bytes": sum(row["stderr_bytes"] for row in rows),
            "frame_count": sum(row["frame_count"] for row in rows),
            "model_tokens": None,
            "model_usage_status": "unobserved; CLI harness has no model boundary",
        }
        for category, rows in groups.items()
    }


def timed_call(callable_: Any) -> tuple[Any, int]:
    started = time.perf_counter_ns()
    value = callable_()
    return value, time.perf_counter_ns() - started
