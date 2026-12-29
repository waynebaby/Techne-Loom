"""Measure B06 historical storage groups and a derived-file reuse prototype.

The replay runs are synthetic local experiments using real archived file bytes;
they are reported separately from the historical runs. No production workflow
or artifact is opened for writing.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import stat
import tempfile
import time
import tracemalloc
import zipfile
from collections import Counter, defaultdict
from pathlib import Path, PurePosixPath
from typing import Any, Iterable


SCALES = (1, 10, 100, 1000)
DERIVED_GROUPS = ("workflow.analysis.json", "workflow.dataflow.json")


def _digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _safe_parts(name: str) -> tuple[str, ...]:
    path = PurePosixPath(name)
    if path.is_absolute() or any(part in ("", ".", "..") for part in path.parts):
        raise ValueError(f"unsafe artifact path: {name}")
    return path.parts


def _read_tree(root: Path) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for path in root.rglob("*"):
        if path.is_file() and not path.is_symlink():
            name = path.relative_to(root).as_posix()
            _safe_parts(name)
            files[name] = path.read_bytes()
    return files


def _read_artifacts(path: Path) -> dict[str, bytes]:
    if path.is_dir():
        return _read_tree(path)
    if not path.is_file():
        raise ValueError(f"artifact source is not a file or directory: {path}")
    if not zipfile.is_zipfile(path):
        raise ValueError(f"artifact source is not a ZIP archive: {path}")
    files: dict[str, bytes] = {}
    with zipfile.ZipFile(path) as archive:
        for item in archive.infolist():
            if item.is_dir():
                continue
            _safe_parts(item.filename)
            mode = item.external_attr >> 16
            if stat.S_ISLNK(mode):
                raise ValueError(f"artifact contains a symbolic link: {item.filename}")
            files[item.filename] = archive.read(item)
    return files


def _valid_paths(files: dict[str, bytes], runtime: str) -> dict[str, bytes]:
    prefix = next((candidate for candidate in (f"subtitle/{runtime}/valid/", f"{runtime}/valid/")
                   if any(name.startswith(candidate) for name in files)), f"subtitle/{runtime}/valid/")
    return {name[len(prefix):]: data for name, data in files.items() if name.startswith(prefix)
            and not name.endswith(".lock")}


def _group(path: str) -> str:
    if path.startswith("audit/"):
        return "audit/" + PurePosixPath(path).name
    name = PurePosixPath(path).name
    if path == "run.json":
        return "canonical_workflow_instance"
    if name.endswith(".events.jsonl") or name.endswith(".events.jsonl.meta.json"):
        return "events"
    if name.endswith(".operations.jsonl"):
        return "operation_ledger"
    if name.endswith(".json"):
        return "supporting_json_input"
    if path.startswith("business/"):
        return "business_artifact"
    return "other"


def _historical_profile(files: dict[str, bytes], runtime: str) -> dict[str, Any]:
    selected = _valid_paths(files, runtime)
    by_group: dict[str, list[tuple[str, bytes]]] = defaultdict(list)
    for path, data in selected.items():
        by_group[_group(path)].append((path, data))
    groups: dict[str, Any] = {}
    for name, rows in sorted(by_group.items()):
        counts = Counter(_digest(data) for _, data in rows)
        groups[name] = {
            "file_count": len(rows),
            "total_bytes": sum(len(data) for _, data in rows),
            "unique_content_count": len(counts),
            "repeated_content_files": sum(count for count in counts.values() if count > 1),
            "size_bytes_by_path": {path: len(data) for path, data in rows},
            "sha256_by_path": {path: _digest(data) for path, data in rows},
        }
    return {"file_count": len(selected), "total_bytes": sum(map(len, selected.values())), "groups": groups}


def _write_durable(path: Path, data: bytes) -> tuple[int, int]:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("xb") as stream:
        write_started = time.perf_counter_ns()
        stream.write(data)
        stream.flush()
        write_ns = time.perf_counter_ns() - write_started
        sync_started = time.perf_counter_ns()
        os.fsync(stream.fileno())
        fsync_ns = time.perf_counter_ns() - sync_started
    return write_ns, fsync_ns


def _canonical_bytes(value: Any) -> bytes:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode("utf-8")


def _validate_visible(paths: Iterable[Path], expected: bytes) -> None:
    digest = _digest(expected)
    for path in paths:
        _need(path.is_file() and not path.is_symlink(), f"logical artifact path is not visible as a regular file: {path}")
        _need(path.stat().st_nlink == 1, f"logical artifact path has an alias: {path}")
        _need(_digest(path.read_bytes()) == digest, f"content digest mismatch at {path}")


def _need(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _start_memory() -> None:
    tracemalloc.start()


def _finish_memory() -> int:
    _, peak = tracemalloc.get_traced_memory()
    tracemalloc.stop()
    return peak


def replay_experiment(source: bytes, repetitions: int, root: Path) -> dict[str, Any]:
    """Compare direct immutable copies with digest references plus recovery."""
    _need(repetitions > 0, "repetitions must be positive")
    value = json.loads(source)
    serialized = _canonical_bytes(value)
    direct_root = root / "direct"
    reuse_root = root / "reuse"

    direct_write_ns = direct_fsync_ns = direct_serialize_ns = 0
    direct_write_bytes = 0
    _start_memory()
    direct_visible = 0
    for index in range(repetitions):
        serialize_started = time.perf_counter_ns()
        rendered = _canonical_bytes(value)
        direct_serialize_ns += time.perf_counter_ns() - serialize_started
        target = direct_root / f"step-{index:04d}" / "workflow.analysis.json"
        write_ns, sync_ns = _write_durable(target, rendered)
        direct_write_ns += write_ns
        direct_fsync_ns += sync_ns
        direct_write_bytes += len(rendered)
        _validate_visible([target], rendered)
        direct_visible += 1
        target.unlink()
    direct_peak = _finish_memory()

    blob_digest = _digest(serialized)
    blob = reuse_root / "blobs" / f"{blob_digest}.blob"
    reference_count = 0
    reuse_write_ns = reuse_fsync_ns = reuse_serialize_ns = reuse_write_bytes = 0
    _start_memory()
    serialize_started = time.perf_counter_ns()
    serialized = _canonical_bytes(value)
    reuse_serialize_ns += time.perf_counter_ns() - serialize_started
    write_ns, sync_ns = _write_durable(blob, serialized)
    reuse_write_ns += write_ns
    reuse_fsync_ns += sync_ns
    reuse_write_bytes += len(serialized)
    for index in range(repetitions):
        ref_path = reuse_root / "refs" / f"step-{index:04d}.json"
        ref = {"logical_path": f"step-{index:04d}/workflow.analysis.json",
               "sha256": blob_digest, "length": len(serialized), "mode": "0600"}
        serialize_started = time.perf_counter_ns()
        ref_bytes = _canonical_bytes(ref)
        reuse_serialize_ns += time.perf_counter_ns() - serialize_started
        write_ns, sync_ns = _write_durable(ref_path, ref_bytes)
        reuse_write_ns += write_ns
        reuse_fsync_ns += sync_ns
        reuse_write_bytes += len(ref_bytes)
        reference_count += 1
    reuse_peak = _finish_memory()

    # Recovery materializes ordinary files, never hardlinks or symlinks.
    recovery_root = reuse_root / "view"
    recovery_write_ns = recovery_fsync_ns = recovery_bytes = 0
    recovery_started = time.perf_counter_ns()
    visible_count = 0
    for ref_path in sorted((reuse_root / "refs").glob("*.json")):
        ref = json.loads(ref_path.read_bytes())
        logical = PurePosixPath(ref["logical_path"])
        _need(not logical.is_absolute() and ".." not in logical.parts,
              "reuse manifest contains an unsafe logical path")
        source_blob = reuse_root / "blobs" / f"{ref['sha256']}.blob"
        content = source_blob.read_bytes()
        _need(len(content) == ref["length"] and _digest(content) == ref["sha256"],
              "reuse blob is missing or has a digest mismatch")
        target = recovery_root.joinpath(*logical.parts)
        write_ns, sync_ns = _write_durable(target, content)
        recovery_write_ns += write_ns
        recovery_fsync_ns += sync_ns
        recovery_bytes += len(content)
        _validate_visible([target], content)
        _need(target.stat().st_nlink == 1, f"recovery created an aliased file: {target}")
        visible_count += 1
        target.unlink()
    recovery_ns = time.perf_counter_ns() - recovery_started

    return {
        "repetitions": repetitions,
        "serialized_content_bytes_each": len(serialized),
        "direct_copy": {
            "commit_write_bytes": direct_write_bytes,
            "serialize_ns": direct_serialize_ns,
            "commit_write_ns": direct_write_ns,
            "commit_fsync_ns": direct_fsync_ns,
            "fsync_count": repetitions,
            "peak_memory_bytes": direct_peak,
            "paths_visible_before_recovery": True,
            "readback_digest_valid": direct_visible == repetitions,
        },
        "digest_reuse_experiment": {
            "commit_write_bytes": reuse_write_bytes,
            "serialize_ns": reuse_serialize_ns,
            "commit_write_ns": reuse_write_ns,
            "commit_fsync_ns": reuse_fsync_ns,
            "commit_fsync_count": repetitions + 1,
            "peak_memory_bytes": reuse_peak,
            "blob_count": 1,
            "reference_count": reference_count,
            "paths_visible_before_recovery": False,
            "recovery_ns": recovery_ns,
            "recovery_write_bytes": recovery_bytes,
            "recovery_write_ns": recovery_write_ns,
            "recovery_fsync_ns": recovery_fsync_ns,
            "recovery_fsync_count": repetitions,
            "paths_visible_after_recovery": visible_count == reference_count == repetitions,
            "readback_digest_valid": True,
            "ordinary_files_without_aliases": True,
        },
    }


def state_rewrite_experiment(source: bytes, repetitions: int, root: Path) -> dict[str, Any]:
    """Measure repeated canonical workflow serialization and fsync only."""
    value = json.loads(source)
    write_ns = fsync_ns = serialized_ns = readback_ns = total_bytes = 0
    readback_count = 0
    _start_memory()
    for index in range(repetitions):
        started = time.perf_counter_ns()
        encoded = _canonical_bytes(value)
        serialized_ns += time.perf_counter_ns() - started
        target = root / f"workflow-{index:04d}.json"
        one_write, one_fsync = _write_durable(target, encoded)
        write_ns += one_write
        fsync_ns += one_fsync
        total_bytes += len(encoded)
        readback_started = time.perf_counter_ns()
        _validate_visible([target], encoded)
        readback_ns += time.perf_counter_ns() - readback_started
        target.unlink()
        readback_count += 1
    peak = _finish_memory()
    _need(readback_count == repetitions, "workflow snapshot readback count differs")
    return {"repetitions": repetitions, "serialized_bytes_each": len(encoded),
            "write_bytes": total_bytes, "serialize_ns": serialized_ns, "write_ns": write_ns,
            "fsync_ns": fsync_ns, "fsync_count": repetitions, "readback_ns": readback_ns,
            "peak_memory_bytes": peak, "readback_digest_valid": readback_count == repetitions}


def probe(artifact_source: Path, scales: tuple[int, ...] = SCALES,
          scratch_root: Path | None = None) -> dict[str, Any]:
    before = artifact_source.read_bytes() if artifact_source.is_file() else None
    files = _read_artifacts(artifact_source)
    source_digest = _digest(before) if before is not None else None
    historical: dict[str, Any] = {}
    replay: dict[str, Any] = {}
    state_rewrite: dict[str, Any] = {}
    with tempfile.TemporaryDirectory(prefix="loom-storage-probe-", dir=scratch_root) as temporary:
        temp = Path(temporary)
        for runtime in ("dotnet", "rust"):
            selected = _valid_paths(files, runtime)
            historical[runtime] = _historical_profile(files, runtime)
            replay[runtime] = {}
            for filename in DERIVED_GROUPS:
                candidates = [data for path, data in selected.items()
                              if path.startswith("audit/") and PurePosixPath(path).name == filename]
                _need(bool(candidates), f"historical artifact has no {runtime} {filename}")
                digests = Counter(_digest(data) for data in candidates)
                source = next(data for data in candidates if digests[_digest(data)] > 1) if any(
                    count > 1 for count in digests.values()) else candidates[0]
                replay[runtime][filename] = []
                for count in scales:
                    with tempfile.TemporaryDirectory(dir=temp) as run_root:
                        replay[runtime][filename].append(
                            replay_experiment(source, count, Path(run_root)))
            state_candidates = [data for path, data in selected.items()
                                if path == "run.json"]
            _need(len(state_candidates) == 1, f"historical artifact has no unique {runtime} run.json")
            state_rewrite[runtime] = []
            for count in scales:
                with tempfile.TemporaryDirectory(dir=temp) as run_root:
                    state_rewrite[runtime].append(
                        state_rewrite_experiment(state_candidates[0], count, Path(run_root)))
        if artifact_source.is_file():
            _need(_digest(artifact_source.read_bytes()) == source_digest,
                  "source artifact changed during the experiment")
    return {
        "schema_version": 1,
        "source": str(artifact_source),
        "source_sha256": source_digest,
        "historical_real_run": historical,
        "synthetic_replay_experiment": replay,
        "synthetic_workflow_state_rewrite": state_rewrite,
        "original_state_immutable": True,
        "limitations": [
            "Archived files measure retained output, not historical write amplification or latency.",
            "Synthetic replay timings are local to this host and are not measurements of a Loom run.",
            "Digest references need resolver-mediated recovery; direct-path consumers cannot use them before materialization.",
            "No directory fsync, process-kill crash injection, permission migration, or cross-device recovery was measured.",
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifacts", type=Path, required=True,
                        help="historical compare_subtitle artifact ZIP or extracted directory")
    parser.add_argument("--output-file", type=Path, required=True)
    parser.add_argument("--scales", type=int, nargs="+", default=list(SCALES),
                        help="synthetic replay counts (default: 1 10 100 1000)")
    parser.add_argument("--scratch-root", type=Path,
                        help="optional external scratch directory; useful for RAM-backed temporary storage")
    args = parser.parse_args()
    if any(count < 1 for count in args.scales):
        parser.error("all replay counts must be positive")
    scratch = args.scratch_root.resolve(strict=True) if args.scratch_root else None
    if scratch is not None and not scratch.is_dir():
        parser.error("--scratch-root must be an existing directory")
    report = probe(args.artifacts.resolve(strict=True), tuple(args.scales), scratch)
    args.output_file.parent.mkdir(parents=True, exist_ok=True)
    args.output_file.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({"status": "completed", "output_file": str(args.output_file),
                      "source_sha256": report["source_sha256"]}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
