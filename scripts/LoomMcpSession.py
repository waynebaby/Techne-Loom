"""Reusable JSON-RPC MCP stdio session and bounded independent submission runner."""
from __future__ import annotations

import json
import queue
import subprocess
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Iterable


@dataclass
class McpResponse:
    request_id: int
    method: str
    result: dict[str, Any] | None
    error: dict[str, Any] | None
    latency_ms: float


class McpSession:
    """Own one MCP stdio process; requests remain ordered on the connection."""

    def __init__(self, process: subprocess.Popen[str], startup_ms: float, *, timeout: float):
        self.process = process
        self.timeout = timeout
        self.startup_ms = startup_ms
        self._lines: queue.Queue[str | BaseException | None] = queue.Queue()
        self._stderr: list[str] = []
        self._next_id = 0
        self.measurements: list[dict[str, Any]] = []
        self.server_info: dict[str, Any] | None = None
        self.tools: list[dict[str, Any]] = []
        threading.Thread(target=self._read_stdout, daemon=True).start()
        threading.Thread(target=self._read_stderr, daemon=True).start()

    @classmethod
    def start(cls, apphost: Path, module: str, *, timeout: float = 30.0,
              cwd: Path | None = None) -> "McpSession":
        if module not in ("skill", "agent"):
            raise ValueError("module must be 'skill' or 'agent'")
        start = time.perf_counter_ns()
        process = subprocess.Popen([str(apphost.resolve(strict=True)), module, "mcp", "stdio"],
                                   cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, text=True, encoding="utf-8", bufsize=1)
        return cls(process, (time.perf_counter_ns() - start) / 1_000_000, timeout=timeout)

    def _read_stdout(self) -> None:
        assert self.process.stdout is not None
        try:
            for line in self.process.stdout:
                self._lines.put(line)
        except BaseException as error:
            self._lines.put(error)
        finally:
            self._lines.put(None)

    def _read_stderr(self) -> None:
        assert self.process.stderr is not None
        for line in self.process.stderr:
            self._stderr.append(line)

    def _send(self, value: dict[str, Any]) -> None:
        if self.process.poll() is not None:
            raise ConnectionError(f"MCP child exited with status {self.process.returncode}")
        assert self.process.stdin is not None
        self.process.stdin.write(json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n")
        self.process.stdin.flush()

    def notify(self, method: str, params: dict[str, Any] | None = None) -> None:
        self._send({"jsonrpc": "2.0", "method": method, **({"params": params} if params is not None else {})})

    def request(self, method: str, params: dict[str, Any] | None = None) -> McpResponse:
        self._next_id += 1
        request_id = self._next_id
        message = {"jsonrpc": "2.0", "id": request_id, "method": method}
        if params is not None:
            message["params"] = params
        started = time.perf_counter_ns()
        self._send(message)
        deadline = time.monotonic() + self.timeout
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"MCP request {request_id} ({method}) timed out")
            try:
                line = self._lines.get(timeout=remaining)
            except queue.Empty as error:
                raise TimeoutError(f"MCP request {request_id} ({method}) timed out") from error
            if line is None:
                raise ConnectionError("MCP stdio closed before the response arrived")
            if isinstance(line, BaseException):
                raise ConnectionError(f"MCP stdout reader failed: {line}") from line
            try:
                response = json.loads(line)
            except json.JSONDecodeError as error:
                raise ValueError(f"MCP emitted invalid JSON: {line[:240]!r}") from error
            if not isinstance(response, dict) or response.get("jsonrpc") != "2.0":
                raise ValueError("invalid MCP JSON-RPC envelope")
            if type(response.get("id")) is not int or response["id"] != request_id:
                raise ValueError(f"MCP response id mismatch: expected {request_id}, received {response.get('id')!r}")
            if ("result" in response) == ("error" in response) or not isinstance(
                    response.get("result", response.get("error")), dict):
                raise ValueError("expected exactly one MCP result or error object")
            latency = (time.perf_counter_ns() - started) / 1_000_000
            result, error = response.get("result"), response.get("error")
            sample = {"request_id": request_id, "method": method, "latency_ms": latency,
                      "result_bytes": len(line.encode("utf-8")), "is_error": error is not None}
            self.measurements.append(sample)
            return McpResponse(request_id, method, result, error, latency)

    def initialize(self) -> dict[str, Any]:
        response = self.request("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                                "clientInfo": {"name": "loom-efficiency-probe", "version": "1"}})
        if response.error or response.result is None:
            raise ValueError(f"MCP initialize failed: {response.error}")
        self.server_info = response.result
        self.notify("notifications/initialized")
        return response.result

    def discover(self) -> list[dict[str, Any]]:
        response = self.request("tools/list", {})
        if response.error or response.result is None or not isinstance(response.result.get("tools"), list):
            raise ValueError(f"MCP tool discovery failed: {response.error or response.result}")
        self.tools = response.result["tools"]
        return self.tools

    def call_tool(self, name: str, arguments: dict[str, Any]) -> McpResponse:
        return self.request("tools/call", {"name": name, "arguments": arguments})

    def inspect_workflow_fragment(self, module_prefix: str, workflow_file: Path, operation_id: str,
                                  json_pointer: str, *, max_bytes: int = 64 * 1024,
                                  max_array_items: int = 100, max_depth: int = 16) -> Any:
        """Read one bounded authoritative workflow fragment through the existing MCP tool."""
        if module_prefix not in ("so", "ao") or not operation_id or not json_pointer.startswith("/"):
            raise ValueError("module prefix, operation id, or JSON pointer is invalid")
        response = self.call_tool(f"{module_prefix}_inspect_workflow_fragment", {
            "operation_id": operation_id, "workflow_file": str(workflow_file),
            "json_pointer": json_pointer, "max_bytes": max_bytes,
            "max_array_items": max_array_items, "max_depth": max_depth,
        })
        if response.error or response.result is None or response.result.get("isError") is True:
            raise ValueError(f"workflow fragment inspection failed: {response.error or response.result}")
        structured = response.result.get("structuredContent")
        if isinstance(structured, (dict, list)):
            return structured
        content = response.result.get("content", [])
        texts = [item.get("text") for item in content if isinstance(item, dict) and item.get("type") == "text"]
        if len(texts) != 1 or not isinstance(texts[0], str):
            raise ValueError("workflow fragment result did not contain one JSON text item")
        try:
            value = json.loads(texts[0])
        except json.JSONDecodeError as error:
            raise ValueError("workflow fragment result was not JSON") from error
        if not isinstance(value, (dict, list)):
            raise ValueError("workflow fragment result was not an object or array")
        return value

    def close(self) -> None:
        if self.process.poll() is None:
            try:
                self.notify("exit")
            except (BrokenPipeError, ConnectionError, OSError):
                pass
            if self.process.stdin:
                self.process.stdin.close()
            try:
                self.process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.process.terminate()
                self.process.wait(timeout=2)
        for stream in (self.process.stdout, self.process.stderr):
            if stream:
                stream.close()

    def __enter__(self) -> "McpSession":
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


@dataclass
class BatchItem:
    group_id: str
    workflow_file: str
    operation_id: str
    transition_id: str
    wait_id: str
    result_file: str
    estimated_bytes: int
    prepare: Callable[[], tuple[list[dict[str, Any]], int, dict[str, Any], dict[str, Any]]]
    tool_name: str
    arguments: Callable[[dict[str, Any]], dict[str, Any]]
    dependencies: tuple[str, ...] = ()
    write_targets: tuple[str, ...] = ()


def validate_independent_batch(items: Iterable[BatchItem], *, max_items: int, max_bytes: int) -> list[BatchItem]:
    # Avoid materializing an unbounded iterator before checking the item cap.
    from itertools import islice
    if any(type(value) is not int or value <= 0 for value in (max_items, max_bytes)):
        raise ValueError("batch limits must be positive integers")
    batch = list(islice(items, max_items + 1))
    if not batch or len(batch) > max_items:
        raise ValueError("batch item count is outside configured bounds")
    if any(type(item.estimated_bytes) is not int or item.estimated_bytes < 0 for item in batch):
        raise ValueError("invalid estimated input size")
    if any(not isinstance(value, str) or not value.strip() for item in batch
           for value in (item.group_id, item.operation_id, item.transition_id, item.wait_id)):
        raise ValueError("batch item identity is missing")
    if sum(item.estimated_bytes for item in batch) > max_bytes:
        raise ValueError("batch estimated input bytes exceed configured bound")
    if len({item.operation_id for item in batch}) != len(batch):
        raise ValueError("duplicate operation id in batch")
    if len({item.wait_id for item in batch}) != len(batch):
        raise ValueError("duplicate wait id in batch")
    results = [Path(item.result_file) for item in batch]
    workflows = [Path(item.workflow_file) for item in batch]
    if any(not path.is_absolute() for path in results + workflows):
        raise ValueError("MCP result and workflow paths must be absolute")
    if any(p.is_symlink() or (p.exists() and (not p.is_file() or p.stat().st_nlink != 1)) for p in results):
        raise ValueError("result file is not an independent regular file")
    if len({path.resolve() for path in results + workflows}) != len(batch) + 1:
        raise ValueError("shared result file or workflow alias in independent batch")
    if len({item.group_id for item in batch}) != 1:
        raise ValueError("batch items must belong to one confirmed wait group")
    if len({str(Path(item.workflow_file).resolve()) for item in batch}) != 1:
        raise ValueError("batch items must use one authoritative workflow file")
    if any(item.dependencies for item in batch):
        raise ValueError("dependent transitions must remain serial")
    targets = [target for item in batch for target in item.write_targets]
    for index, left in enumerate(targets):
        for right in targets[index + 1:]:
            if left == right or left.startswith(right + ".") or right.startswith(left + "."):
                raise ValueError("conflicting parent/child output path in independent batch")
    return batch


def _strict_json_equal(left: Any, right: Any) -> bool:
    if type(left) is not type(right):
        return False
    if isinstance(left, dict):
        return left.keys() == right.keys() and all(_strict_json_equal(left[key], right[key]) for key in left)
    if isinstance(left, list):
        return len(left) == len(right) and all(_strict_json_equal(a, b) for a, b in zip(left, right))
    return left == right


def _check_wait_group(item: BatchItem, workflow: dict[str, Any]) -> None:
    groups = workflow.get("activeWaitGroups")
    if not isinstance(groups, list):
        raise ValueError("workflow has no active-wait groups")
    matches = []
    for group in groups:
        if not isinstance(group, dict):
            continue
        group_key = group.get("concurrencyGroupId", group.get("id", group.get("transitionId")))
        for entry in group.get("entries", []):
            transition = entry.get("transitionId") or group.get("transitionId")
            if (transition == item.transition_id and entry.get("waitId") == item.wait_id
                    and entry.get("completed") is not True and group.get("completed") is not True):
                matches.append(group_key)
    if matches != [item.group_id]:
        raise ValueError("item wait is not active in its declared current independent group")


def _read_authoritative_workflow(path: str) -> tuple[dict[str, Any], bytes]:
    try:
        content = Path(path).read_bytes()
        value = json.loads(content)
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError("authoritative workflow file is unavailable or invalid JSON") from error
    if not isinstance(value, dict):
        raise ValueError("authoritative workflow file is not an object")
    return value, content


def _receipt_status(result: dict[str, Any]) -> str | None:
    """Take one unambiguous workflow status from MCP's structured and text views."""
    if type(result.get("isError", False)) is not bool or not isinstance(result.get("content", []), list):
        return None
    views = [result]
    if "structuredContent" in result:
        if not isinstance(result["structuredContent"], dict):
            return None
        views.append(result["structuredContent"])
    for block in result.get("content", []):
        if not isinstance(block, dict):
            return None
        if block.get("type") == "text":
            try:
                decoded = json.loads(block.get("text", ""))
            except (json.JSONDecodeError, TypeError):
                continue
            if isinstance(decoded, dict):
                views.append(decoded)
    statuses = [view["status"] for view in views if "status" in view]
    if statuses and isinstance(statuses[0], str) and all(value == statuses[0] for value in statuses):
        return statuses[0]
    return None


def submit_independent_batch(session: McpSession, items: Iterable[BatchItem], *, module_prefix: str,
                             max_items: int = 100, max_bytes: int = 8 * 1024 * 1024,
                             cancel_after_success: int | None = None) -> list[dict[str, Any]]:
    """Serially dispatch independent items with fresh per-item preflight; never retry uncertainty."""
    if module_prefix != "so":
        raise ValueError("AO batches require a separate AO admission and preflight implementation")
    if cancel_after_success is not None and (type(cancel_after_success) is not int or cancel_after_success < 1):
        raise ValueError("cancellation threshold must be a positive integer")
    batch = validate_independent_batch(items, max_items=max_items, max_bytes=max_bytes)
    records: list[dict[str, Any]] = []
    stopped = ""
    actual_bytes = 0
    success_count = 0
    for item in batch:
        if stopped:
            records.append({"operation_id": item.operation_id, "status": "not_processed",
                            "reason": stopped})
            continue
        try:
            frames, exit_code, workflow, submission = item.prepare()
            persisted, workflow_bytes = _read_authoritative_workflow(item.workflow_file)
            if not _strict_json_equal(persisted, workflow):
                raise ValueError("prepared workflow is not the latest persisted authoritative copy")
            if submission.get("transition_id") != item.transition_id or submission.get("wait_id") != item.wait_id:
                raise ValueError("prepared transition/wait identity differs from the batch item")
            _check_wait_group(item, workflow)
            final_frame = frames[-1] if frames else None
            boundary_path = final_frame.get("payload", {}).get("workflow_file") if isinstance(final_frame, dict) else None
            if not isinstance(boundary_path, str) or Path(boundary_path).resolve() != Path(item.workflow_file).resolve():
                raise ValueError("boundary does not identify the item's authoritative workflow file")
            # Late import avoids making the reusable transport own workflow policy.
            import LoomHandoff
            envelope = LoomHandoff.preflight(frames, exit_code, workflow, submission)
            if item.tool_name != f"{module_prefix}_resume_workflow":
                raise ValueError("batch submission tool does not match the selected MCP module")
            # Preserve the admitted values even if the caller mutates its argument.
            args = item.arguments(json.loads(json.dumps(envelope, allow_nan=False)))
            if (args.get("operation_id") != item.operation_id or args.get("workflow_file") is None
                    or args.get("result_file") != item.result_file):
                raise ValueError("prepared MCP tool arguments do not preserve operation/workflow identity")
            path = Path(item.result_file)
            if not path.is_file() or path.is_symlink() or path.stat().st_nlink != 1:
                raise ValueError("prepared result is not an independent file")
            if actual_bytes + path.stat().st_size > max_bytes:
                raise ValueError("result file exceeds remaining byte bound")
            try:
                with path.open("rb") as source:
                    serialized = source.read(max_bytes - actual_bytes + 1)
                if len(serialized) > max_bytes - actual_bytes:
                    raise ValueError("result file exceeds remaining byte bound")
                result_file_value = json.loads(serialized.decode("utf-8"))
            except (OSError, json.JSONDecodeError) as error:
                raise ValueError("prepared result file is unreadable or invalid JSON") from error
            if not _strict_json_equal(result_file_value, envelope):
                raise ValueError("prepared result file does not exactly match the admitted envelope")
            if args.get("workflow_file") != item.workflow_file:
                raise ValueError("MCP tool arguments changed the authoritative workflow file")
            argument_bytes = len(json.dumps(args, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
            if actual_bytes + len(serialized) + argument_bytes > max_bytes:
                raise ValueError("prepared batch payload exceeds configured total byte bound")
            if Path(item.workflow_file).read_bytes() != workflow_bytes:
                raise ValueError("workflow changed after preflight; refusing stale submit")
            actual_bytes += len(serialized) + argument_bytes
        except Exception as error:
            records.append({"operation_id": item.operation_id, "status": "invalidated",
                            "error": str(error), "submitted": False})
            stopped = "preflight rejected an earlier item"
            continue
        try:
            response = session.call_tool(item.tool_name, args)
        except Exception as error:
            records.append({"operation_id": item.operation_id, "status": "uncertain",
                            "error": str(error), "submitted": "unknown"})
            stopped = "stopped after " + records[-1]["status"]
            continue
        if response.error is not None:
            records.append({"operation_id": item.operation_id, "status": "failed",
                            "request_id": response.request_id, "error": response.error})
            stopped = "stopped after " + records[-1]["status"]
            continue
        result = response.result or {}
        is_error = result.get("isError") is True
        outcome = _receipt_status(result)
        is_error = is_error or outcome in ("failed", "error", "rejected", "cancelled")
        replayed = outcome in ("replayed", "already_applied", "alreadyApplied", "duplicate")
        if not is_error and not replayed and outcome not in (
                "active", "blocked", "waiting", "waitingExternal", "succeeded", "completed"):
            stopped = "missing or unrecognized workflow status"
            records.append({"operation_id": item.operation_id, "status": "uncertain",
                            "request_id": response.request_id, "submitted": "unknown", "reason": stopped})
            continue
        records.append({"operation_id": item.operation_id,
                        "status": "failed" if is_error else "replayed" if replayed else "succeeded",
                        "request_id": response.request_id, "latency_ms": response.latency_ms,
                        "result": result})
        if not is_error and not replayed:
            success_count += 1
        if is_error or cancel_after_success == success_count:
            stopped = "earlier item failed" if is_error else "cancelled after earlier successful item"
    return records
