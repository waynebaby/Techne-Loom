"""Validate and normalize CLI workflow audit artifacts for runtime parity checks."""
from __future__ import annotations

from datetime import datetime
import hashlib
import json
from pathlib import Path, PureWindowsPath
from urllib.parse import urlsplit
from urllib.request import url2pathname
from typing import Any


def _local_path(value: Any, label: str) -> Path:
    if not isinstance(value, str) or not value:
        raise AssertionError(f"audit {label} is missing")
    # Windows drive letters and verbatim drive paths are local filesystem
    # syntax. The '?' in a verbatim prefix is not a query delimiter.
    windows = PureWindowsPath(value)
    drive = windows.drive.removeprefix("\\\\?\\")
    if windows.is_absolute() and len(drive) == 2 and drive.endswith(":"):
        return Path(value)
    parsed = urlsplit(value)
    if parsed.scheme:
        if (parsed.scheme != "file" or parsed.netloc.lower() not in ("", "localhost")
                or parsed.query or parsed.fragment):
            raise AssertionError(f"audit {label} is not a local file URL: {value!r}")
        value = url2pathname(parsed.path)
        if not Path(value).is_absolute():
            raise AssertionError(f"audit {label} is not an absolute file URL: {value!r}")
    if value.replace("\\", "/").startswith("//"):
        raise AssertionError(f"audit {label} is not a local drive path: {value!r}")
    return Path(value)


def _resolved(path: Path) -> Path:
    """Compare Windows verbatim drive paths and file URLs by verified local identity."""
    full = path.resolve(strict=True)
    # Rust canonicalize() uses the extended path namespace. A file: URL
    # for that same file resolves without the prefix on Windows.
    if full.drive.startswith("\\\\?\\") and len(full.drive) == 6 and full.drive[5] == ":":
        plain = Path(str(full)[4:]).resolve(strict=True)
        if full.samefile(plain):
            return plain
        raise AssertionError(f"verbatim audit path resolves to a different file: {full}")
    return full


def _file_under(value: Any, root: Path, label: str) -> tuple[Path, bytes]:
    path = _local_path(value, label)
    try:
        resolved = _resolved(path)
        resolved.relative_to(root)
    except (OSError, ValueError) as error:
        raise AssertionError(f"audit {label} escapes or is missing from step directory: {path}") from error
    if not resolved.is_file():
        raise AssertionError(f"audit {label} is not a regular file: {resolved}")
    return resolved, resolved.read_bytes()


def _sha(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def normalize_audit(payload: dict[str, Any], workflow: Path) -> None:
    """Verify audit material on disk, then replace volatile paths, sizes and hashes.

    `payload` is the decoded CLI response object. It is normalized in place so
    corresponding .NET and Rust events can be compared without hiding content
    or identity differences.
    """
    manifest = payload.get("audit_artifacts")
    if not isinstance(manifest, dict):
        raise AssertionError("CLI response has no audit_artifacts object")
    workflow = _resolved(workflow)
    source = json.loads(workflow.read_text(encoding="utf-8"))
    workflow_id = source.get("instanceId")
    if manifest.get("workflow_id") != workflow_id:
        raise AssertionError(f"audit workflow identity mismatch: {manifest.get('workflow_id')!r} != {workflow_id!r}")
    step_value = manifest.get("step_directory")
    step_path = _resolved(_local_path(step_value, "step_directory")) if isinstance(step_value, str) else None
    if step_path is None or not step_path.is_dir():
        raise AssertionError("audit step_directory is missing or not a directory")
    root = step_path
    output_root = manifest.get("output_root")
    expected_root = _resolved(_local_path(output_root, "output_root")) if isinstance(output_root, str) else None
    if expected_root is None or step_path.parent.parent != expected_root:
        raise AssertionError("audit step directory does not match output_root/wf-*/step-*")
    step_name = step_path.name
    if not step_name.startswith("step-") or not step_name[5:9].isdigit():
        raise AssertionError(f"audit step directory has an invalid sequence name: {step_name!r}")
    if int(step_name[5:9]) != manifest.get("sequence"):
        raise AssertionError("audit sequence does not match step directory")
    if step_name[10:] != manifest.get("action"):
        raise AssertionError("audit action does not match step directory")
    if step_path.parent.name != f"wf-{str(workflow_id).replace('.', '-').replace(' ', '-')}":
        # Sanitization may replace other punctuation; still require the workflow
        # identifier to be represented in the owning directory.
        if not str(workflow_id).replace('.', '-').replace(' ', '-') in step_path.parent.name:
            raise AssertionError("audit workflow directory does not match workflow identity")

    artifact_names = {
        "mermaid_file": "workflow.mermaid.md",
        "html_file": "workflow.html",
        "analysis_file": "workflow.analysis.json",
        "dataflow_file": "workflow.dataflow.json",
        "workflow_backup_file": "workflow.json",
        "compile_feedback_file": "workflow.compile-feedback.json",
    }
    resolved: dict[str, Path] = {}
    contents: dict[str, bytes] = {}
    for key, expected_name in artifact_names.items():
        value = manifest.get(key)
        if value is None:
            continue
        path, data = _file_under(value, root, key)
        if path.name != expected_name:
            raise AssertionError(f"audit {key} has unexpected filename: {path.name!r}")
        resolved[key], contents[key] = path, data

    if "workflow_backup_file" not in resolved:
        raise AssertionError("audit response has no workflow backup")
    backup = json.loads(contents["workflow_backup_file"])
    active = payload["status"] == "active"
    if active and (backup.get("currentNodeId") != payload["current_node_id"]
                   or backup.get("status") != "running"):
        raise AssertionError("progress backup does not describe the emitted step")
    if active:
        # A later state has no entrance timestamp yet at an intermediate tick.
        # Keep all graph fields and all timestamps that already existed exact.
        current = backup["nodes"][payload["current_node_id"]].get("entranceTime")
        for key, node in source["nodes"].items():
            prior = backup["nodes"].get(key, {})
            if current and node.get("entranceTime") and "entranceTime" not in prior:
                if datetime.fromisoformat(node["entranceTime"]) < datetime.fromisoformat(current):
                    raise AssertionError("progress lost an earlier state entrance")
                del node["entranceTime"]
    for key in ("instanceId", "context", "nodes") if active else ("instanceId", "status", "context", "currentNodeId", "nodes"):
        if backup.get(key) != source.get(key):
            raise AssertionError(f"audit workflow backup differs from persisted workflow field {key!r}")
    if "mermaid_file" in resolved:
        mermaid = contents["mermaid_file"].decode("utf-8")
        opening = mermaid.find("```mermaid")
        if opening < 0 or mermaid.find("\n```", opening + len("```mermaid")) < 0:
            raise AssertionError("audit Mermaid artifact is incomplete")
    if "html_file" in resolved:
        html = contents["html_file"].decode("utf-8").lower()
        if "<html" not in html or "</html>" not in html:
            raise AssertionError("audit HTML artifact is incomplete")
    for key in ("analysis_file", "dataflow_file", "compile_feedback_file"):
        if key in resolved:
            json.loads(contents[key])

    delivery = manifest.get("mermaid_delivery")
    if delivery is not None:
        if not isinstance(delivery, dict):
            raise AssertionError("mermaid_delivery is not an object")
        for key, artifact_key in (("mermaid_file", "mermaid_file"), ("html_file", "html_file")):
            if artifact_key in resolved:
                linked = _resolved(_local_path(delivery.get(key), f"mermaid_delivery.{key}"))
                if linked != resolved[artifact_key]:
                    raise AssertionError(f"mermaid_delivery {key} points to another file")
                prefix = key.removesuffix("_file")
                if delivery.get(f"{prefix}_exists") is not True or delivery.get(f"{prefix}_readable") is not True:
                    raise AssertionError(f"mermaid_delivery does not report {prefix} as readable")
                data = contents[artifact_key]
                if delivery.get(f"{prefix}_size_bytes") != len(data) or delivery.get(f"{prefix}_sha256") != _sha(data):
                    raise AssertionError(f"mermaid_delivery {prefix} size/hash does not match file bytes")
        for key, artifact_key in (("analysis_sha256", "analysis_file"), ("dataflow_sha256", "dataflow_file")):
            if artifact_key in resolved and delivery.get(key) != _sha(contents[artifact_key]):
                raise AssertionError(f"mermaid_delivery {key} does not match file bytes")

    must_show = payload.get("must_show_to_user_files")
    if not isinstance(must_show, list):
        raise AssertionError("must_show_to_user_files is missing or not an array")
    shown: list[str] = []
    shown_paths: list[Path] = []
    for item in must_show:
        path = _resolved(_local_path(item, "must_show_to_user_files entry"))
        if not path.is_file():
            raise AssertionError(f"must_show_to_user_files points to a non-file: {path}")
        shown_paths.append(path)
        shown.append(path.name)
    required_paths = set(resolved.values())
    if not required_paths.issubset(set(shown_paths)):
        missing = sorted(path.name for path in required_paths - set(shown_paths))
        raise AssertionError(f"must_show_to_user_files omits audit artifacts: {missing}")

    # Normalize only machine-generated location and integrity fields. Artifact
    # names, action, workflow identity, and content-derived report fields remain.
    manifest["output_root"] = "<audit-root>"
    manifest["step_directory"] = "<audit-step>"
    manifest["sequence"] = 0
    for key in artifact_names:
        if key in resolved:
            manifest[key] = resolved[key].name
    if delivery is not None:
        delivery["step_directory"] = "<audit-step>" if delivery.get("step_directory") else None
        for key in ("mermaid_file", "html_file"):
            if key in resolved:
                delivery[key] = resolved[key].name
        if delivery.get("card_input_file"):
            delivery["card_input_file"] = Path(delivery["card_input_file"]).name
        for key in ("mermaid_size_bytes", "html_size_bytes"):
            if key in delivery:
                delivery[key] = 0
        for key in ("mermaid_sha256", "html_sha256", "analysis_sha256", "dataflow_sha256"):
            if key in delivery:
                delivery[key] = "<sha256>"
    payload["must_show_to_user_files"] = shown
