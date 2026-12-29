"""Offline, fail-closed preflight for an SO resume result.

This module never reads files or calls Loom. The caller supplies the complete
SO frames, the same persisted workflow copy, and a proposed result-file object.
The returned object is ready to serialize as ``--result-file`` input.
"""

from __future__ import annotations

from typing import Any


def _need(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _field(value: dict[str, Any], snake: str, camel: str | None = None) -> Any:
    if snake in value:
        return value[snake]
    if camel and camel in value:
        return value[camel]
    return None


def _resolve(root: Any, path: str) -> tuple[bool, Any]:
    """Resolve a direct or dotted JSON path while preserving missing versus null."""
    if not isinstance(path, str) or not path:
        return False, None
    parts = path.split(".")
    _need(all(part.strip() for part in parts), "path contains an empty segment")
    if isinstance(root, dict) and path in root:
        return True, root[path]
    current = root
    for part in parts:
        if isinstance(current, dict) and part in current:
            current = current[part]
        else:
            return False, None
    return True, current


def _json_type(value: Any) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, int):
        return "integer"
    if isinstance(value, float):
        return "number"
    if isinstance(value, str):
        return "string"
    if isinstance(value, list):
        return "array"
    if isinstance(value, dict):
        return "object"
    return "unknown"


def _check_type(path: str, value: Any, declaration: dict[str, Any]) -> None:
    expected = declaration.get("type")
    nullable = declaration.get("nullable")
    _need(isinstance(expected, str) and type(nullable) is bool,
          f"field catalog is incomplete for '{path}'")
    actual = _json_type(value)
    _need(actual != "null" or nullable, f"field '{path}' is not nullable")
    if actual == "null":
        return
    compatible = {
        "any": True,
        "boolean": actual == "boolean",
        "integer": actual == "integer",
        "number": actual in ("integer", "number"),
        "string": actual == "string",
        "object": actual == "object",
        "array": actual == "array",
    }
    _need(compatible.get(expected, False),
          f"field '{path}' expects JSON type '{expected}', received '{actual}'")
    item_type = declaration.get("item_type", declaration.get("itemType"))
    if item_type is not None:
        _need(expected == "array" and isinstance(item_type, str),
              f"field catalog has invalid item type for '{path}'")
        _need(all(_matches_type(item, item_type) for item in value),
              f"field '{path}' contains an item outside JSON type '{item_type}'")
    value_type = declaration.get("value_type", declaration.get("valueType"))
    if value_type is not None:
        _need(expected == "object" and isinstance(value_type, str),
              f"field catalog has invalid value type for '{path}'")
        _need(all(_matches_type(item, value_type) for item in value.values()),
              f"field '{path}' contains a value outside JSON type '{value_type}'")


def _matches_type(value: Any, expected: str) -> bool:
    actual = _json_type(value)
    if expected == "any":
        return True
    if expected == "number":
        return actual in ("integer", "number")
    return actual == expected


def _pending_waits(workflow: dict[str, Any]) -> list[tuple[str, str]]:
    groups = workflow.get("activeWaitGroups")
    _need(isinstance(groups, list), "workflow has no active-wait catalog")
    pending: list[tuple[str, str]] = []
    for group in groups:
        if not isinstance(group, dict) or group.get("completed") is True or group.get("timedOut") is True:
            continue
        entries = group.get("entries")
        _need(isinstance(entries, list), "active wait group has no entries; refusing to guess")
        for entry in entries:
            if not isinstance(entry, dict) or entry.get("completed") is True or entry.get("timedOut") is True:
                continue
            transition_id = entry.get("transitionId") or group.get("transitionId")
            wait_id = entry.get("waitId")
            _need(isinstance(transition_id, str) and transition_id,
                  "pending wait has no transition id")
            _need(isinstance(wait_id, str) and wait_id,
                  f"pending transition '{transition_id}' has no wait id")
            pending.append((transition_id, wait_id))
    _need(bool(pending), "workflow has no active wait to resume")
    return pending


def _declaration_map(fields: Any) -> dict[str, dict[str, Any]]:
    _need(isinstance(fields, list), "boundary has no context-field catalog")
    result: dict[str, dict[str, Any]] = {}
    for field in fields:
        _need(isinstance(field, dict) and isinstance(field.get("path"), str),
              "boundary contains an invalid context-field declaration")
        path = field["path"]
        _need(path not in result, f"boundary has duplicate context-field declaration '{path}'")
        result[path] = field
    return result


def _runtime_owned_path(path: str, declarations: dict[str, dict[str, Any]]) -> str | None:
    if declarations.get(path, {}).get("owner") == "runtime":
        return path
    path_is_declared = path in declarations
    for field_path, declaration in declarations.items():
        if declaration.get("owner") != "runtime":
            continue
        if field_path.startswith(path + ".") or (
            not path_is_declared and path.startswith(field_path + ".")
        ):
            return field_path
    return None


def _is_declared_wait_target(path: str, targets: set[str]) -> bool:
    return any(path == target or path.startswith(target + ".") for target in targets)


def _validate_destination(path: str, value: Any, declarations: dict[str, dict[str, Any]],
                          *, allow_runtime_owner: bool = False) -> None:
    declaration = declarations.get(path)
    _need(declaration is not None, f"projection destination '{path}' is not in the context-field catalog")
    owner = declaration.get("owner")
    _need(owner in ("caller", "user", "agent", "runtime"),
          f"projection destination '{path}' has unknown ownership")
    runtime_path = _runtime_owned_path(path, declarations)
    _need(runtime_path is None or allow_runtime_owner,
          f"projection destination '{path}' is runtime-owned")
    _check_type(path, value, declaration)


def _source_value(source: Any, payload: dict[str, Any], context: dict[str, Any], result: Any) -> tuple[bool, Any]:
    _need(isinstance(source, str), "output binding source is not a string")
    if source == "$result":
        return True, result
    if source.startswith("$payload:"):
        return _resolve(payload, source[len("$payload:"):])
    if source.startswith("$context:"):
        return _resolve(context, source[len("$context:"):])
    raise ValueError(f"unsupported output binding source '{source}'")


def _project_context(context: dict[str, Any], path: str, value: Any) -> dict[str, Any]:
    """Mirror runtime outputPath projection without mutating the persisted workflow."""
    parts = path.split(".")
    _need(all(part.strip() for part in parts), "outputPath contains an empty path segment")
    # Copy only the containers on the write path. The rest of the snapshot,
    # including potentially large manifests, is only read by _source_value.
    projected = context.copy()
    current = projected
    for part in parts[:-1]:
        child = current.get(part, {})
        _need(isinstance(child, dict), "outputPath collides with persisted workflow context")
        current[part] = child.copy()
        current = current[part]
    current[parts[-1]] = value
    return projected


def preflight(frames: list[dict[str, Any]], exit_code: int, workflow: dict[str, Any], submission: dict[str, Any]) -> dict[str, Any]:
    """Validate one SO boundary and return its minimal CLI resume envelope.

    ``submission`` must contain ``transition_id`` and ``payload``. Optional
    ``case_id``/``run_id`` claims are checked against the workflow; ``wait_id``
    is required for parallel waits and checked whenever supplied. Replays,
    stale frames, terminal/error results, missing values,
    extra payload keys, type mismatches, and runtime-owned destinations fail.
    """
    _need(isinstance(frames, list) and bool(frames), "SO output has no frames")
    _need(type(exit_code) is int, "exit code must be an integer")
    _need(isinstance(workflow, dict) and isinstance(submission, dict),
          "workflow and submission must be objects")
    _need(workflow.get("status") == "waitingExternal",
          "persisted workflow is not waiting; inspect current state before resuming")

    for frame in frames[:-1]:
        _need(isinstance(frame, dict) and frame.get("type") == "progress"
              and isinstance(frame.get("payload"), dict)
              and frame["payload"].get("status") == "active",
              "only active progress frames may precede the final SO boundary")
    final = frames[-1]
    _need(isinstance(final, dict) and final.get("type") == "boundary"
          and isinstance(final.get("payload"), dict),
          "final SO frame is not a resumable boundary")
    boundary = final["payload"]
    _need(exit_code == 3 and boundary.get("status") == "blocked",
          "SO boundary and exit code disagree")
    _need(boundary.get("can_resume") is True and boundary.get("fresh_instance_required") is False,
          "SO boundary does not authorize resuming this workflow copy")
    warnings = boundary.get("context_field_warnings", [])
    _need(warnings is None or (isinstance(warnings, list) and not warnings),
          "SO boundary has context-field warnings; inspect current state before resuming")

    case_id = workflow.get("caseId")
    run_id = workflow.get("runId")
    instance_id = workflow.get("instanceId")
    _need(all(isinstance(item, str) and item for item in (case_id, run_id, instance_id)),
          "persisted workflow identity is incomplete")
    _need(boundary.get("case_id") == case_id and boundary.get("run_id") == run_id
          and boundary.get("instance_id") == instance_id,
          "SO boundary identity does not match the persisted workflow")
    claimed_case = _field(submission, "case_id", "caseId")
    claimed_run = _field(submission, "run_id", "runId")
    _need(claimed_case is None or claimed_case == case_id,
          "submission case identity does not match the persisted workflow")
    _need(claimed_run is None or claimed_run == run_id,
          "submission run identity does not match the persisted workflow")

    pending = _pending_waits(workflow)
    transition_id = submission.get("transition_id")
    _need(isinstance(transition_id, str) and transition_id,
          "submission has no transition_id")
    matching = [wait for tid, wait in pending if tid == transition_id]
    _need(bool(matching), "transition_id is not pending on the persisted workflow")
    supplied_wait = submission.get("wait_id")
    _need("wait_id" not in submission or isinstance(supplied_wait, str) and supplied_wait,
          "wait_id must be a non-empty string when supplied")
    _need(len(pending) == 1 or supplied_wait is not None,
          "wait_id is required when multiple waits are pending")
    _need(len(matching) == 1 or supplied_wait is not None,
          "wait_id is required to disambiguate this transition's waits")
    selected_wait = matching[0] if supplied_wait is None else supplied_wait
    _need(selected_wait in matching, "wait_id is stale or belongs to another transition")
    cancelled = workflow.get("fanoutCancellationSignals", [])
    _need(isinstance(cancelled, list), "workflow cancellation catalog is invalid")
    _need(not any(isinstance(item, dict) and item.get("waitId") == selected_wait
                  and item.get("lateResultsIgnored", True) is True for item in cancelled),
          "wait_id has been cancelled")

    nodes = workflow.get("nodes")
    _need(isinstance(nodes, dict) and isinstance(nodes.get(transition_id), dict),
          "pending transition is missing from the persisted workflow")
    transition = nodes[transition_id]
    command = transition.get("command", {})
    _need(isinstance(command, dict), "pending transition command is invalid")
    parameters = command.get("parameters", {})
    _need(isinstance(parameters, dict), "pending transition parameters are invalid")
    declared_required = parameters.get("requiredInputs", [])
    _need(isinstance(declared_required, list) and all(isinstance(item, str) and item for item in declared_required),
          "transition requiredInputs are invalid")
    projection = boundary.get("projection_contract")
    _need(isinstance(projection, dict), "boundary projection contract is missing")
    _need(projection.get("required_inputs") == declared_required
          and projection.get("resume_output_key") == parameters.get("resumeOutputKey")
          and projection.get("output_path") == transition.get("outputPath")
          and projection.get("projection_mode") == parameters.get("projectionMode"),
          "boundary projection contract is stale or conflicts with the persisted transition")
    _need(boundary.get("required_inputs") == declared_required,
          "boundary required_inputs conflict with the persisted transition")

    payload = submission.get("payload")
    _need(isinstance(payload, dict), "submission payload must be an object")

    bindings = parameters.get("outputBindings", {})
    _need(isinstance(bindings, dict), "transition outputBindings are invalid")
    declarations = _declaration_map(boundary.get("context_fields"))
    context = workflow.get("context")
    _need(isinstance(context, dict), "persisted workflow context is invalid")
    is_wait_resume = transition.get("stepKind") == "waitResume"
    wait_targets: set[str] = set()
    if is_wait_resume:
        output_target = projection.get("output_path")
        if isinstance(output_target, str) and output_target:
            wait_targets.add(output_target)
        wait_targets.update(path for path in bindings if isinstance(path, str) and path)

    result_key = projection.get("resume_output_key")
    _need(result_key is None or isinstance(result_key, str) and result_key and "." not in result_key,
          "resumeOutputKey must name one top-level payload key")
    result_value: Any = payload
    if result_key is not None:
        _need(result_key in payload, f"resumeOutputKey '{result_key}' is missing")
        result_value = payload[result_key]
    elif transition.get("outputPath") is not None:
        _need(bool(payload), "outputPath projection requires a non-empty payload object")

    allowed_keys = {key.split(".", 1)[0] for key in declared_required}
    if result_key is not None:
        allowed_keys.add(result_key)
    for source in bindings.values():
        _need(isinstance(source, str), "output binding source is invalid")
        if source.startswith("$payload:"):
            allowed_keys.add(source[len("$payload:"):].split(".", 1)[0])
    if is_wait_resume:
        allowed_keys.update(key for key in payload if _is_declared_wait_target(key, wait_targets))
    _need(set(payload).issubset(allowed_keys),
          f"payload contains undeclared top-level keys: {sorted(set(payload) - allowed_keys)}")
    for key in payload:
        runtime_path = _runtime_owned_path(key, declarations)
        _need(runtime_path is None or is_wait_resume and _is_declared_wait_target(key, wait_targets),
              f"payload field '{key}' is runtime-owned")

    output_path = projection.get("output_path")
    projected_context = context
    if isinstance(output_path, str) and output_path:
        _validate_destination(output_path, result_value, declarations, allow_runtime_owner=is_wait_resume)
        projected_context = _project_context(context, output_path, result_value)
    elif output_path is not None:
        raise ValueError("outputPath must be a string when present")

    # Required inputs can come from prior steps, never from this step's outputs.
    for key in declared_required:
        _, value = _resolve(payload, key)
        if value is None:
            _, value = _resolve(context, key)
        _need(value is not None, f"required input '{key}' is missing from payload and workflow context")
        declaration = declarations.get(key)
        if declaration is not None:
            _need(declaration.get("owner") in ("caller", "user", "agent", "runtime"),
                  f"required input '{key}' has unknown ownership")
            _check_type(key, value, declaration)

    for destination, source in bindings.items():
        _need(isinstance(destination, str) and destination, "output binding destination is invalid")
        present, value = _source_value(source, payload, projected_context, result_value)
        _need(present, f"output binding source for '{destination}' is missing")
        passthrough = source == f"$context:{destination}"
        _validate_destination(destination, value, declarations,
                              allow_runtime_owner=is_wait_resume or passthrough)

    result = {"transition_id": transition_id, "payload": payload}
    if supplied_wait is not None:
        result["wait_id"] = selected_wait
    return result
