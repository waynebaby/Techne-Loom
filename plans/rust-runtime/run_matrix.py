#!/usr/bin/env python3
"""Run independent .NET regression selections and Rust native CLI smoke families.

This runner deliberately does not compare runtime outputs. A passing family means
both configured suites ran successfully; it is not cross-runtime parity evidence.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

FAMILIES: dict[str, dict[str, Any]] = {
    "D": {
        "dotnet": [
            {
                "project": "tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/Techne.Loom.SkillOrchestrator.Tests.csproj",
                "tests": [
                    "ContextFieldCatalogTests",
                    "ContextFieldRuntimeAdmissionTests",
                    "ContextFieldExpressionTypeAnalyzerTests",
                    "ContextFieldProjectionValidatorTests",
                    "WorkflowDraftImportTests.CanonicalDraftSurvivesNoOpRoundTrip",
                    "CSharpExpressionCompilerTests",
                    "ExpressionCompilerRouterTests",
                    "ExpressionCompilerCacheTests",
                    "WorkflowScriptHostSecurityTests",
                    "WorkflowScriptRuntimeVersionTests.WorkflowScript_MismatchedRuntimeVersionFailsBeforeScriptExecution",
                    "WorkflowScriptVerificationTests",
                ],
            },
        ],
        "rust": ["tests/rust/runtime_smoke.py"],
        "coverage": [
            "D01 catalog presence/null/false distinctions and typed context admission",
            "D02 context type projection, declared containers, and expression typing safeguards",
            "D03 expression router/cache and script host security regression classes",
            "Rust native CLI Build/compile/run/resume/stale-result/false-pass smoke",
        ],
        "missing": [
            "Exact D01-D03 cross-runtime result/diagnostic comparison is not performed.",
            "CLI smoke does not replace the shared Rust/.NET Lua vector test or exercise every D02 invalid representation.",
            "D03 cache behavior across changed language, catalog, and permission sets is not compared across runtimes.",
        ],
    },
    "S": {
        "dotnet": [
            {
                "project": "tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/Techne.Loom.SkillOrchestrator.Tests.csproj",
                "tests": [
                    "WorkflowFileExecutionServiceTests.RunAsync_ExecutesDeterministicWorkflowAndPersistsTerminalState",
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_UseOnlyTheCanonicalFileAcrossServiceInstances",
                    "WorkflowFileExecutionServiceTests.ResumeAsync_FailedExternalResultClearsWaitGroup",
                    "SkillOrchestratorExecutionTests.StartOrAdvanceAsync_EvaluatesGatePredicateAndRequiredOutputs",
                    "EventSidecarLineageBehaviorTests.CliRun_RewritesEventSidecarWhenWorkflowInstanceChanges",
                ],
            },
            {
                "project": "tests/dotnet/Techne.Loom.AgentOrchestrator.Tests/Techne.Loom.AgentOrchestrator.Tests.csproj",
                "tests": [
                    "AoSessionlessWorkflowTests.CliRun_WithWorkflowFileExecutesWithoutSessionArtifacts",
                    "AoSessionlessWorkflowTests.CliRunAndResume_WithWorkflowFileRecoverFromPlanWithoutSession",
                    "WorkflowContextFieldExecutionTests.RunAsync_ContextDeltaTypeMismatch_FailsBeforeWorkflowFileChanges",
                ],
            },
        ],
        "rust": ["tests/rust/runtime_smoke.py"],
        "coverage": [
            "S01 deterministic SO file workflow run, persistence, and wait-result lifecycle regression",
            "S02 AO sessionless workflow-file run and plan recovery regression",
            "S03 canonical file identity across service instances and external-result failure handling regression",
            "Rust native CLI smoke exercises firstPass guard/pass and external wait/resume lifecycle",
        ],
        "missing": [
            "Rust apphost smoke does not establish AO/SO state-machine parity or process-restart durability parity.",
            "No .NET-versus-Rust workflow state, history, event, or audit artifacts are compared.",
            "Additional S01 firstPass no-pass target compile cases and S02 no-progress blocking distinctions are not jointly executed.",
        ],
    },
    "W": {
        "dotnet": [
            {
                "project": "tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/Techne.Loom.SkillOrchestrator.Tests.csproj",
                "tests": [
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_WhenAnyResponseSelectsWinnerAndIgnoresLoser",
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_WhenAnyPassWaitsForPassingBranch",
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_WhenAllPassJoinsAfterEveryBranchAndProjectsSeparately",
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_WhenExpressionJoinsEarlyAndSignalsPendingBranch",
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_WhenFanoutTimesOutRoutesAndSignalsPendingBranches",
                    "WorkflowFileExecutionServiceTests.RunAsync_WhenFanoutTimeoutExpiresWithoutResumeRoutesTimeoutTarget",
                    "WorkflowFileExecutionServiceTests.RunAndResumeAsync_WhenFanoutOutputsOverlapFailsBeforeExternalWaits",
                ],
            },
            {
                "project": "tests/dotnet/Techne.Loom.AgentOrchestrator.Tests/Techne.Loom.AgentOrchestrator.Tests.csproj",
                "tests": [
                    "AoSessionlessWorkflowTests.CliRunAndResume_WithWorkflowFileWaitsForAllFanoutErrorsBeforeRouting",
                    "AoSessionlessWorkflowTests.CliRunAndResume_WithWorkflowFileLetsPassingBranchWinAfterSiblingError",
                    "AoSessionlessWorkflowTests.CliRunAndResume_WithWorkflowFileWaitsForAllWhenAllPassBranchesBeforeNoPass",
                    "AoSessionlessWorkflowTests.CliRunAndResume_WithWorkflowFileWaitsForAllBranchesAfterWhenExpressionError",
                    "AoSessionlessWorkflowTests.CliRunAndResume_WithWorkflowFileProjectsFanoutCancellationSignals",
                    "AoSessionlessWorkflowTests.CliCompile_FanoutWithContractRefsIsRejected",
                    "AoSessionlessWorkflowTests.CliCompile_WhenAllPassRejectsOverlappingBranchOutputPaths",
                    "AoSessionlessWorkflowTests.CliCompile_FirstPassRejectsFanoutOnlyRoutes",
                ],
            },
        ],
        "rust": ["tests/rust/fanout_smoke.py"],
        "coverage": [
            "W01-W06 .NET fan-out joins, errors, cancellation signals, timeout routing, and overlap/contractRefs rejection",
            "Rust native fanout smoke exercises W01-W06 join, retry, timeout, stale ID, and cancellation scenarios",
        ],
        "missing": [
            "The smoke suites do not compare exact event/history/output bytes or transition/wait ID mappings.",
            "The Rust smoke uses controlled sequential input order; it is not an independent scheduler or cancellation-timing parity proof.",
        ],
    },
    "X": {
        "dotnet": [
            {
                "project": "tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/Techne.Loom.SkillOrchestrator.Tests.csproj",
                "tests": [
                    "AskScopedSubmissionStoreTests.CreateStandaloneAsk_DoesNotRequireWorkflowAndReturnsAnswersAndReceipt",
                    "AskScopedHttpWorkerTests.WorkflowBoundary_UsesSameHttpAskSessionForValidatedResume",
                    "AskScopedHttpWorkerTests.SubmittedReceipt_MapsNestedAnswersAndPreservesOptionalSkip",
                    "WorkflowFileExecutionServiceTests.ResumeFromStandaloneAskReceipt_RejectsWithoutMutatingWorkflow",
                    "McpStdioServerTests.Server_HandlesInitializeListCallAndNotificationsOverNewlineDelimitedJson",
                    "McpStdioServerTests.Server_RejectsToolAccessBeforeInitialize",
                    "McpStdioServerTests.Server_RejectsDuplicateInitializeAndInvalidArguments",
                    "SoMcpStdioCliTests.Cli_McpStdio_ExposesOnlySoWorkflowTools",
                    "SkillOrchestratorCliBehaviorTests.CliHelp_ListsDirectApphostCommands",
                    "LoomRuntimePackageTests.Catalog_MapsSupportedRidsAndExactPackageUrls",
                    "RuntimePackagePolicyTests.RuntimeProjects_UseRidSpecificSelfContainedSingleFilePackaging",
                ],
            },
            {
                "project": "tests/dotnet/Techne.Loom.AgentOrchestrator.Tests/Techne.Loom.AgentOrchestrator.Tests.csproj",
                "tests": [
                    "AoStandaloneAskCliTests.AskStartSubmitResult_DoesNotRequireWorkflowAndReturnsTypedReceipt",
                    "AoMcpStdioCliTests.Cli_McpStdio_ExposesOnlyAoWorkflowTools",
                    "AoSessionlessWorkflowTests.CliResume_OfflineAskUserSubmissionAppliesAndReplays",
                    "AoSessionlessWorkflowTests.CliResume_AskIdAppliesSubmittedAskUserReceipt",
                    "UnifiedLoomCliTests.ModuleHelpOmitsTopLevelGuideAndAskCommands",
                ],
            },
        ],
        "rust": ["tests/rust/cli_smoke.py", "tests/rust/ask_smoke.py", "tests/rust/attachment_smoke.py", "tests/rust/workflow_ask_smoke.py", "tests/rust/offline_smoke.py", "tests/rust/mcp_smoke.py"],
        "coverage": [
            "X01 standalone and workflow Ask receipt boundaries, worker receipt mapping, and AO ask replay regression",
            "X02 .NET MCP framing/tool access and AO/SO native MCP smoke",
        ],
        "missing": [
            "Native Ask covers loopback pairing, workflow ownership and untrusted text. Offline import covers typed answers. File and audio uploads run over loopback HTTP without browser automation.",
            "X03-X05 broad tool catalog, invocation side effects, restart, and unified CLI baselines are not fully mapped by this family runner.",
            "Protocol stdout/stderr and side effects are checked within each smoke/test, not compared byte-for-byte across runtime implementations.",
        ],
    },
}


def fqn_filter(tests: list[str]) -> str:
    return "|".join(f"FullyQualifiedName~{test}" for test in tests)


def trx_data(path: Path) -> tuple[dict[str, int], list[dict[str, str]]]:
    root = ET.parse(path).getroot()
    counters = next(
        (element for element in root.iter() if element.tag.rsplit("}", 1)[-1] == "Counters"),
        None,
    )
    if counters is None:
        raise ValueError(f"TRX has no Counters element: {path}")
    keys = ("total", "executed", "passed", "failed", "error", "timeout", "aborted", "notExecuted")
    counts = {key: int(counters.attrib.get(key, "0")) for key in keys}
    results = [
        {
            "test_name": element.attrib.get("testName", ""),
            "outcome": element.attrib.get("outcome", ""),
        }
        for element in root.iter()
        if element.tag.rsplit("}", 1)[-1] == "UnitTestResult"
    ]
    return counts, results


def trx_counts(path: Path) -> dict[str, int]:
    return trx_data(path)[0]


def test_name_matches(pinned: str, actual: str) -> bool:
    # xUnit emits unqualified names for test classes in the global namespace.
    name = actual.partition("(")[0].strip()
    if "." not in pinned:
        return name.rpartition(".")[0].split(".")[-1] == pinned
    return name == pinned or name.endswith("." + pinned)


def verify_pinned_test_results(
    pinned_tests: list[str], results: list[dict[str, str]],
) -> list[dict[str, Any]]:
    verified = []
    for pinned in pinned_tests:
        matches = [item for item in results if test_name_matches(pinned, item["test_name"])]
        if not matches:
            raise ValueError(f"pinned .NET test/class did not appear in TRX: {pinned}")
        nonpassed = [
            {"test_name": item["test_name"], "outcome": item["outcome"]}
            for item in matches
            if item["outcome"].casefold() != "passed"
        ]
        if nonpassed:
            raise ValueError(f"pinned .NET test/class has non-passed TRX results: {pinned}: {nonpassed}")
        verified.append({"pinned": pinned, "matched_count": len(matches), "passed_count": len(matches)})
    return verified


def run_command(command: list[str], workspace: Path, timeout: int | None) -> dict[str, Any]:
    started = time.monotonic()
    try:
        result = subprocess.run(
            command,
            cwd=workspace,
            capture_output=True,
            text=True,
            check=False,
            timeout=timeout,
        )
        return {
            "command": command,
            "exit_code": result.returncode,
            "stdout": result.stdout,
            "stderr": result.stderr,
            "duration_seconds": round(time.monotonic() - started, 3),
        }
    except subprocess.TimeoutExpired as error:
        return {
            "command": command,
            "exit_code": None,
            "stdout": error.stdout.decode(errors="replace") if isinstance(error.stdout, bytes) else error.stdout or "",
            "stderr": error.stderr.decode(errors="replace") if isinstance(error.stderr, bytes) else error.stderr or "",
            "duration_seconds": round(time.monotonic() - started, 3),
            "timeout_seconds": timeout,
            "error": "command timed out",
        }
    except OSError as error:
        return {
            "command": command,
            "exit_code": None,
            "stdout": "",
            "stderr": str(error),
            "duration_seconds": round(time.monotonic() - started, 3),
            "error": "command could not start",
        }


def run_dotnet_group(
    group: dict[str, Any], family: str, index: int, args: argparse.Namespace,
    run_dir: Path, workspace: Path,
) -> dict[str, Any]:
    project = workspace / group["project"]
    if not project.is_file():
        return {"status": "blocked", "project": group["project"], "error": "test project not found"}
    result_dir = run_dir / family / f"dotnet-{index:02d}"
    result_dir.mkdir(parents=True)
    trx_name = f"{family.lower()}-{index:02d}.trx"
    command = [
        args.dotnet,
        "test",
        str(project),
        "--configuration",
        args.configuration,
        *( ["--no-restore"] if args.no_restore else [] ),
        "--filter",
        fqn_filter(group["tests"]),
        "--logger",
        f"trx;LogFileName={trx_name}",
        "--results-directory",
        str(result_dir),
        "--nologo",
    ]
    result = run_command(command, workspace, args.timeout)
    trx_path = result_dir / trx_name
    result.update({
        "project": group["project"],
        "pinned_tests": group["tests"],
        "filter": fqn_filter(group["tests"]),
        "trx_path": str(trx_path),
        "trx": None,
    })
    if result["exit_code"] != 0:
        result["status"] = "failed" if result["exit_code"] is not None else "blocked"
        if trx_path.is_file():
            try:
                result["trx"] = trx_counts(trx_path)
            except (ET.ParseError, ValueError) as error:
                result["trx_error"] = str(error)
        return result
    if not trx_path.is_file():
        result["status"] = "failed"
        result["error"] = "dotnet test succeeded but expected TRX file is missing"
        return result
    try:
        counts, test_results = trx_data(trx_path)
        pinned_results = verify_pinned_test_results(group["tests"], test_results)
    except (ET.ParseError, ValueError) as error:
        result["status"] = "failed"
        result["trx_error"] = str(error)
        return result
    result["trx"] = counts
    result["pinned_test_results"] = pinned_results
    if counts["executed"] <= 0:
        result["status"] = "failed"
        result["error"] = "TRX reports zero executed tests for this pinned selection"
    elif counts["failed"] or counts["error"] or counts["timeout"] or counts["aborted"]:
        result["status"] = "failed"
        result["error"] = "TRX reports failing, errored, timed out, or aborted tests"
    else:
        result["status"] = "passed"
    return result


def run_family(family: str, args: argparse.Namespace, run_dir: Path, workspace: Path) -> dict[str, Any]:
    definition = FAMILIES[family]
    family_dir = run_dir / family
    family_dir.mkdir(parents=True, exist_ok=True)
    dotnet_results = [
        run_dotnet_group(group, family, index, args, run_dir, workspace)
        for index, group in enumerate(definition["dotnet"], start=1)
    ]
    rust_results = []
    for script in definition["rust"]:
        target = workspace / script
        if not target.is_file():
            rust_results.append({
                "script": script, "status": "blocked", "error": "native CLI smoke script not found",
            })
            continue
        rust_results.append(run_command(
            [args.python, str(target), str(args.apphost)],
            workspace,
            args.timeout,
        ) | {"script": script})
        rust_results[-1]["status"] = "passed" if rust_results[-1]["exit_code"] == 0 else (
            "failed" if rust_results[-1]["exit_code"] is not None else "blocked"
        )
    failed = any(item["status"] != "passed" for item in [*dotnet_results, *rust_results])
    summary = {
        "schema_version": "loom-runtime-matrix-family.v1",
        "family": family,
        "evidence_collection_status": "failed" if failed else "completed",
        "relationship": {
            "type": "independent-regression-coverage",
            "exact_parity_asserted": False,
            "comparisons_performed": [],
        },
        "dotnet": dotnet_results,
        "rust_native_cli_smokes": rust_results,
        "coverage_description": definition["coverage"],
        "known_missing_items": definition["missing"],
        "no_parity_claim": True,
    }
    path = run_dir / f"{family}.json"
    path.write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return summary


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", type=Path, default=Path.cwd())
    parser.add_argument("--apphost", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--dotnet", default="dotnet")
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument("--configuration", default="Release")
    parser.add_argument("--no-restore", action="store_true", help="pass --no-restore to every dotnet test invocation")
    parser.add_argument("--timeout", type=int, default=1800)
    parser.add_argument("--families", default="D,S,W,X")
    args = parser.parse_args(argv)
    args.workspace = args.workspace.resolve()
    args.apphost = args.apphost.resolve()
    args.artifacts = args.artifacts.resolve()
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    workspace = args.workspace
    if not workspace.is_dir():
        print(f"workspace directory not found: {workspace}", file=sys.stderr)
        return 2
    if not args.apphost.is_file():
        print(f"Rust apphost not found: {args.apphost}", file=sys.stderr)
        return 2
    families = [value.strip().upper() for value in args.families.split(",") if value.strip()]
    if not families or any(family not in FAMILIES for family in families):
        print(f"invalid family list: {args.families}", file=sys.stderr)
        return 2
    run_stamp = time.strftime("%Y%m%d-%H%M%S", time.gmtime())
    run_dir = args.artifacts / f"matrix-{run_stamp}-{os.getpid()}"
    run_dir.mkdir(parents=True, exist_ok=False)
    summaries: dict[str, Any] = {}
    for family in families:
        summaries[family] = run_family(family, args, run_dir, workspace)
    aggregate = {
        "schema_version": "loom-runtime-matrix.v1",
        "run_directory": str(run_dir),
        "families": {
            family: summary["evidence_collection_status"] for family, summary in summaries.items()
        },
        "exact_parity_asserted": False,
        "overall_status": (
            "completed" if all(s["evidence_collection_status"] == "completed" for s in summaries.values())
            else "failed"
        ),
    }
    aggregate_path = run_dir / "summary.json"
    aggregate_path.write_text(json.dumps(aggregate, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(aggregate_path)
    return 0 if aggregate["overall_status"] == "completed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
