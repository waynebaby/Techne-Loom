using System.Reflection;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.AgentOrchestrator.Models;
using Techne.Loom.AgentOrchestrator.Runtime;
using Techne.Loom.Common.Documentation;
using Techne.Loom.Common.TaskTracking.Runtime;
namespace Techne.Loom.AgentOrchestrator.Cli;

internal static class AoCommandHandlers
{
    internal static WorkflowFragmentRuntime FragmentRuntime { get; } = new(
        "dotnet-ao", GetRuntimeVersion(), (workflow, catalog) =>
        {
            var result = AoWorkflowCompileValidator.ValidateWorkflowInstance(workflow, catalog, null, requireContextFieldCatalog: true);
            if (result.HasErrors)
            {
                throw new InvalidOperationException(string.Join(Environment.NewLine,
                    result.Diagnostics.Select(diagnostic => $"[{diagnostic.RuleId}] {diagnostic.Message}")));
            }
        }, SupportsDescriptionEvidenceReuse: true);

    internal static WorkflowFragmentDesignCli FragmentDesign { get; } = new("agent", FragmentRuntime, CompileFragmentDesignAsync);

    private static async Task<string> CompileFragmentDesignAsync(string path, string? auditOutput, ContextFieldCatalog catalog)
    {
        var json = await File.ReadAllTextAsync(path).ConfigureAwait(false);
        var artifacts = await WriteCompileValidationArtifactsAsync(path, auditOutput, json, pinnedCatalog: catalog).ConfigureAwait(false);
        Console.Error.WriteLine($"Validation artifacts: {artifacts.StepDirectory}");
        return Path.GetFullPath(artifacts.StepDirectory);
    }
    private static readonly JsonSerializerOptions FragmentJsonOptions = new(JsonSerializerDefaults.Web)
    {
        WriteIndented = false,
    };

    public const string UsageText = """
        Usage: loom agent --guide | --help | ask start --contract-file <path> | ask result --ask-id <id> | ask wait --ask-id <id> [--wait-timeout-seconds <seconds>] | mcp stdio | --patch --patch-content-file <path> --patch-target <path> --from-line <n> --to-line <n> | --schema-demo-output <directory> | --workflow-script --mode build|edit|export --input-file <path> --output-file <path> [--script-file <path>] [--base-workflow-file <path>] [--verify-script <path> --reference-workflow-file <path> --verification-output-file <path>] [--audit-output <path>] [--workspace-root <path>] | compile --workflow-file <path> [--audit-output <path>] [--workspace-root <path>] | prompt-plan --objective-file <path> [--context-file <path>] | prompt-replan --workflow-file <path> --tbr-id <id> [--objective-file <path>] | run --workflow-file <path> [--context-file <path>] [--operation-id <id>] [--audit-output <path>] | resume --workflow-file <path> (--result-file <path> | --ask-id <id> | --offline-submission-file <path>) [--wait-for-ask [--wait-timeout-seconds <seconds>]] [--operation-id <id>] [--audit-output <path>] | status --workflow-file <path> | inspect-workflow-fragment --workflow-file <path> [--json-pointer <pointer>] [--max-bytes <n>] [--max-array-items <n>] [--max-object-properties <n>] [--max-depth <n>]
        Compatibility session forms remain available: prompt-replan --session-dir <path> --session-id <id>, run --objective-file <path> --session-dir <path> [--instance-file <path>], and resume --session-dir <path> --session-id <id>. Prefer the canonical --workflow-file forms.
        inspect-workflow-fragment returns summary metadata without --json-pointer; an explicit JSON Pointer returns a bounded fragment, and truncation metadata explains exceeded limits.
        compile writes the full workflow JSON to the audit workflow.json file and returns its path instead of printing the contents inline.
        Both fragment inspection commands accept --max-bytes <n>; the default is 262,144 bytes (256 KiB). Use --max-bytes 524288 to raise the limit.
        --workflow-script accepts file paths only. Prepare the complete script, input, optional base/reference workflow, and verifier before one call. Build uses Build(WorkflowScriptInput input); edit uses Edit(WorkflowInstance workflow, WorkflowScriptInput input). Verification checks the actual and reference WorkflowInstance. Export reads a draft or unstarted workflow JSON from --input-file and writes an Edit C# starter to --output-file; the apphost handles JSON parsing and serialization; it does not use --script-file. The script host permits the workflow model facade and synchronous pure computation only; arbitrary file, network, process, reflection, assembly-loading, async, and Task APIs are rejected.
        B+ diagnostic: inspect-contract-fragment --workflow-file <path> or --contract-file <path> --json-pointer <pointer> [--max-bytes <n>] [--max-array-items <n>] [--max-object-properties <n>] [--max-depth <n>]
        """;

    public static async Task<int> HandlePatchAsync(IReadOnlyList<string> args)
    {
        CliFileInputGuard.RejectInlineContentOptions(
            args,
            "AO --patch",
            "--patch-content",
            "--patch-text",
            "--replacement",
            "--replacement-text");
        var patchContentFile = AoCliOptions.GetRequiredOption(args, "--patch-content-file");
        var patchTarget = AoCliOptions.GetRequiredOption(args, "--patch-target");
        CliFileInputGuard.RequireExistingFiles(
            ("--patch-content-file", patchContentFile),
            ("--patch-target", patchTarget));
        var request = new TextFilePatchRequest(
            patchContentFile,
            patchTarget,
            AoCliOptions.GetRequiredInt32Option(args, "--from-line"),
            AoCliOptions.GetRequiredInt32Option(args, "--to-line"));

        var result = await TextFilePatchService.ApplyAsync(request).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["patch_target"] = result.PatchTarget,
            ["applied_from_line"] = result.AppliedFromLine,
            ["applied_to_line"] = result.AppliedToLine,
            ["patch_line_count"] = result.PatchLineCount,
            ["original_line_count"] = result.OriginalLineCount,
            ["updated_line_count"] = result.UpdatedLineCount,
        }));
        return 0;
    }

    public static async Task<int> HandleGuideAsync(IReadOnlyList<string> args)
    {
        if (args.Count > 0)
        {
            throw new ArgumentException("The --guide command accepts no additional arguments.");
        }

        var result = await DocumentationBundleInstaller.InstallAsync(
            typeof(AoCommandHandlers).Assembly,
            "guides/ao-guide.md").ConfigureAwait(false);
        foreach (var warning in result.Warnings)
        {
            Console.Error.WriteLine($"Warning: {warning}");
        }

        Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, string>(StringComparer.Ordinal)
        {
            ["version"] = result.Version,
            ["docs_root"] = result.DocsRoot,
            ["guide_path"] = result.GuidePath,
            ["contract_docs_root"] = result.ContractsRoot,
            ["contract_index_path"] = result.ContractsIndexPath,
            ["builder_template_path"] = result.BuilderTemplatePath,
        }));
        return 0;
    }

    public static async Task<int> HandleCompileAsync(IReadOnlyList<string> args)
    {
        var workflowFile = AoCliOptions.GetRequiredOption(args, "--workflow-file");
        var auditOutput = AoCliOptions.GetOption(args, "--audit-output");
        var workspaceRoot = AoCliOptions.GetOption(args, "--workspace-root");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);
        EnsureOptionAbsent(args, "--plan-file", "compile");
        EnsureOptionAbsent(args, "--context-file", "compile");

        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile));
        var json = await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false);
        var auditArtifacts = await WriteCompileValidationArtifactsAsync(workflowFile, auditOutput, json, workspaceRoot).ConfigureAwait(false);
        Console.Error.WriteLine($"Validation artifacts: {auditArtifacts.StepDirectory}");
        var workflowJsonFile = Path.GetFullPath(auditArtifacts.WorkflowBackupFile);
        Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["status"] = "succeeded",
            ["workflow_json_file"] = workflowJsonFile,
            ["workflow_json_bytes"] = new FileInfo(workflowJsonFile).Length,
            ["compile_audit_path"] = Path.GetFullPath(auditArtifacts.StepDirectory),
        }));
        return 0;
    }

    public static async Task<int> HandleInspectWorkflowFragmentAsync(IReadOnlyList<string> args)
    {
        var workflowFile = AoCliOptions.GetRequiredOption(args, "--workflow-file");
        var operationId = AoCliOptions.GetOption(args, "--operation-id");
        var jsonPointer = AoCliOptions.GetOption(args, "--json-pointer");
        var limits = new WorkflowFragmentLimits(
            AoCliOptions.GetOptionalInt32Option(args, "--max-bytes", WorkflowFragmentLimits.Default.MaxBytes),
            AoCliOptions.GetOptionalInt32Option(args, "--max-array-items", WorkflowFragmentLimits.Default.MaxArrayItems),
            AoCliOptions.GetOptionalInt32Option(args, "--max-depth", WorkflowFragmentLimits.Default.MaxDepth))
        {
            MaxObjectProperties = AoCliOptions.GetOptionalInt32Option(args, "--max-object-properties", WorkflowFragmentLimits.Default.MaxObjectProperties),
        };
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile));
        var result = await WorkflowFragmentReader.ReadAsync(workflowFile, jsonPointer, limits).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(result with { OperationId = operationId }, FragmentJsonOptions));
        return 0;
    }

    public static async Task<int> HandleInspectContractFragmentAsync(IReadOnlyList<string> args)
    {
        var workflowFile = AoCliOptions.GetOption(args, "--workflow-file");
        var contractFile = AoCliOptions.GetOption(args, "--contract-file");
        var jsonPointer = AoCliOptions.GetOption(args, "--json-pointer") ?? string.Empty;
        if (string.IsNullOrWhiteSpace(workflowFile) == string.IsNullOrWhiteSpace(contractFile))
        {
            throw new InvalidOperationException("Provide exactly one of --workflow-file or --contract-file.");
        }

        var limits = new WorkflowFragmentLimits(
            AoCliOptions.GetOptionalInt32Option(args, "--max-bytes", WorkflowFragmentLimits.Default.MaxBytes),
            AoCliOptions.GetOptionalInt32Option(args, "--max-array-items", WorkflowFragmentLimits.Default.MaxArrayItems),
            AoCliOptions.GetOptionalInt32Option(args, "--max-depth", WorkflowFragmentLimits.Default.MaxDepth))
        {
            MaxObjectProperties = AoCliOptions.GetOptionalInt32Option(args, "--max-object-properties", WorkflowFragmentLimits.Default.MaxObjectProperties),
        };

        ContractBinding binding;
        string? assetRoot;
        if (!string.IsNullOrWhiteSpace(workflowFile))
        {
            CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile!));
            var workflow = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile!).ConfigureAwait(false));
            binding = workflow.ContractBinding
                ?? throw new InvalidOperationException("The workflow does not declare contractBinding.");
            assetRoot = binding.AssetRootPath;
            if (string.IsNullOrWhiteSpace(assetRoot) && !string.IsNullOrWhiteSpace(binding.AssetRootInput))
            {
                assetRoot = Convert.ToString(PathValueAccessor.GetValue(workflow.Context, binding.AssetRootInput));
            }
        }
        else
        {
            CliFileInputGuard.RequireExistingFiles(("--contract-file", contractFile!));
            var fullContractPath = Path.GetFullPath(contractFile!);
            binding = new ContractBinding
            {
                Path = fullContractPath,
                AssetRootPath = Path.GetDirectoryName(fullContractPath),
            };
            assetRoot = binding.AssetRootPath;
        }

        var result = await new ContractContextProvider().ReadAsync(binding, [jsonPointer], assetRoot, limits).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(result, FragmentJsonOptions));
        return 0;
    }

    public static async Task<int> HandlePromptPlanAsync(IReadOnlyList<string> args, AoPropertyWriter writer)
    {
        var objectiveFile = AoCliOptions.GetRequiredOption(args, "--objective-file");
        var contextFile = AoCliOptions.GetOption(args, "--context-file");
        CliFileInputGuard.RequireExistingFiles(("--objective-file", objectiveFile), ("--context-file", contextFile));
        var objective = await File.ReadAllTextAsync(objectiveFile).ConfigureAwait(false);
        var context = await LoadContextAsync(contextFile).ConfigureAwait(false);
        var promptArtifacts = AoPromptBuilder.BuildPlanPromptArtifacts(objective, context);

        WritePromptPayload(
            writer,
            new AoPromptPayload(
                Command: "prompt-plan",
                PromptKind: "plan",
                PromptTemplateVersion: AoPromptBuilder.PromptTemplateVersion,
                Prompt: promptArtifacts.Prompt,
                Blocks: promptArtifacts.Blocks,
                AllowedNodeKinds: promptArtifacts.AllowedNodeKinds,
                AllowedCommandKinds: promptArtifacts.AllowedCommandKinds,
                ObjectiveFile: Path.GetFullPath(objectiveFile),
                ContextFile: string.IsNullOrWhiteSpace(contextFile) ? null : Path.GetFullPath(contextFile),
                RequiresTerminalTbrPath: true));
        return 0;
    }

    public static async Task<int> HandlePromptReplanAsync(IReadOnlyList<string> args, AoPropertyWriter writer)
    {
        if (AoCliOptions.GetOption(args, "--workflow-file") is not null)
        {
            return await HandleWorkflowFilePromptReplanAsync(args, writer).ConfigureAwait(false);
        }

        var sessionDirectory = AoCliOptions.GetRequiredOption(args, "--session-dir");
        var sessionId = AoCliOptions.GetRequiredOption(args, "--session-id");
        var instanceFile = AoCliOptions.GetRequiredOption(args, "--instance-file");
        var tbrId = AoCliOptions.GetRequiredOption(args, "--tbr-id");
        CliFileInputGuard.RequireExistingFiles(("--instance-file", instanceFile));

        RuntimeArtifactPathGuard.EnsureSessionDirectoryOutsideSkillDirectory(sessionDirectory);
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(instanceFile, "--instance-file");

        var artifacts = AoSessionArtifactPaths.ResolveExisting(sessionDirectory, sessionId);
        var snapshot = await new AoWorkflowStore().LoadAsync(artifacts.WorkflowFile).ConfigureAwait(false);
        var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(instanceFile).ConfigureAwait(false));
        AoWorkflowStore.EnsureSessionCompatible(instance);
        var sessionStore = new AoWorkflowStore();
        if (File.Exists(artifacts.RuntimeWorkflowFile))
        {
            await sessionStore.LoadRuntimeWorkflowAsync(artifacts.RuntimeWorkflowFile).ConfigureAwait(false);
        }
        var existingPointer = await Runtime.AoRuntimeService.ReadRuntimeWorkflowPointerAsync(artifacts.RuntimeWorkflowPointerFile).ConfigureAwait(false);
        if (!string.IsNullOrWhiteSpace(existingPointer) && File.Exists(existingPointer))
        {
            await sessionStore.LoadRuntimeWorkflowAsync(existingPointer).ConfigureAwait(false);
        }
        if (!instance.Nodes.TryGetValue(tbrId, out var selectedNode) || selectedNode is not ToBeRefinedTransition selectedTbr)
        {
            throw new InvalidOperationException($"Workflow instance '{Path.GetFullPath(instanceFile)}' does not contain a tbr node with id '{tbrId}'.");
        }

        if (string.IsNullOrWhiteSpace(selectedTbr.TargetNodeId))
        {
            throw new InvalidOperationException($"Workflow instance '{Path.GetFullPath(instanceFile)}' contains tbr node '{tbrId}' without a targetNodeId, so AO cannot emit a valid replan contract.");
        }

        ValidatePlanContractsOrThrow(instance);
        var predecessorStateIds = FindPredecessorStateIds(instance, tbrId);
        if (predecessorStateIds.Count == 0)
        {
            throw new InvalidOperationException($"Unable to resolve predecessor state ids for tbr node '{tbrId}'.");
        }

        await RegisterRuntimeWorkflowPointerAsync(artifacts.RuntimeWorkflowPointerFile, instanceFile).ConfigureAwait(false);

        var selectedFrontierAction = TryGetNestedString(snapshot.Context, "plan_meta", "selected_frontier_action")
            ?? snapshot.NextFrontier?.FirstOrDefault()
            ?? "unspecified-frontier-action";
        var remainingTbrIds = instance.GetTransitionNodes().Values
            .OfType<ToBeRefinedTransition>()
            .Select(static transition => transition.Id)
            .Where(id => !string.Equals(id, tbrId, StringComparison.Ordinal))
            .ToArray();
        var promptArtifacts = AoPromptBuilder.BuildReplanPromptArtifacts(
            snapshot.Objective,
            snapshot,
            instance,
            selectedTbr,
            predecessorStateIds,
            selectedFrontierAction,
            remainingTbrIds);

        WritePromptPayload(
            writer,
            new AoPromptPayload(
                Command: "prompt-replan",
                PromptKind: "replan",
                PromptTemplateVersion: AoPromptBuilder.PromptTemplateVersion,
                Prompt: promptArtifacts.Prompt,
                Blocks: promptArtifacts.Blocks,
                AllowedNodeKinds: promptArtifacts.AllowedNodeKinds,
                AllowedCommandKinds: promptArtifacts.AllowedCommandKinds,
                SessionId: artifacts.SessionId,
                WorkflowFile: artifacts.WorkflowFile,
                WorkflowInstanceFile: Path.GetFullPath(instanceFile),
                BoundaryReason: snapshot.LastBoundaryReason,
                PendingRequirements: snapshot.PendingRequirements,
                NextFrontier: snapshot.NextFrontier,
                HumanOrAgentHint: snapshot.HumanOrAgentHint,
                LastTransitionId: snapshot.LastTransitionId,
                SelectedFrontierAction: selectedFrontierAction,
                SelectedTbrId: selectedTbr.Id,
                SelectedTbrPredecessorStateIds: predecessorStateIds,
                SelectedTbrTargetNodeId: selectedTbr.TargetNodeId,
                SelectedTbrDesignNotes: selectedTbr.DesignNotes,
                RemainingTbrIds: remainingTbrIds));
        return 0;
    }

    private static async Task<int> HandleWorkflowFilePromptReplanAsync(IReadOnlyList<string> args, AoPropertyWriter writer)
    {
        var workflowFile = AoCliOptions.GetRequiredOption(args, "--workflow-file");
        var objectiveFile = AoCliOptions.GetOption(args, "--objective-file");
        var tbrId = AoCliOptions.GetRequiredOption(args, "--tbr-id");
        EnsureOptionAbsent(args, "--session-dir", "prompt-replan --workflow-file");
        EnsureOptionAbsent(args, "--session-id", "prompt-replan --workflow-file");
        EnsureOptionAbsent(args, "--instance-file", "prompt-replan --workflow-file");
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile), ("--objective-file", objectiveFile));

        var normalizedWorkflowFile = Path.GetFullPath(workflowFile);
        await using var workflowLock = await WorkflowFileLock.AcquireAsync(normalizedWorkflowFile).ConfigureAwait(false);
        var instance = await CanonicalWorkflowFileStore.LoadAsync(normalizedWorkflowFile).ConfigureAwait(false);
        if (!instance.Nodes.TryGetValue(tbrId, out var selectedNode) || selectedNode is not ToBeRefinedTransition selectedTbr)
        {
            throw new InvalidOperationException($"Workflow file '{normalizedWorkflowFile}' does not contain a tbr node with id '{tbrId}'.");
        }

        if (string.IsNullOrWhiteSpace(selectedTbr.TargetNodeId))
        {
            throw new InvalidOperationException($"Workflow file '{normalizedWorkflowFile}' contains tbr node '{tbrId}' without a targetNodeId, so AO cannot emit a valid replan contract.");
        }

        ValidatePlanContractsOrThrow(instance);
        var predecessorStateIds = FindPredecessorStateIds(instance, tbrId);
        if (predecessorStateIds.Count == 0)
        {
            throw new InvalidOperationException($"Unable to resolve predecessor state ids for tbr node '{tbrId}'.");
        }

        var baseSnapshot = AoRuntimeWorkflowBridge.ToSnapshot(instance);
        var objective = string.IsNullOrWhiteSpace(objectiveFile)
            ? TryGetContextString(baseSnapshot.Context, "objective") ?? baseSnapshot.Objective
            : await File.ReadAllTextAsync(objectiveFile).ConfigureAwait(false);
        var waitGroup = instance.ActiveWaitGroups.FirstOrDefault();
        var snapshot = baseSnapshot with
        {
            Objective = objective,
            Status = instance.Status switch
            {
                WorkflowStatus.Succeeded => "completed",
                WorkflowStatus.Failed => "failed",
                _ => "blocked",
            },
            CurrentNodeId = instance.CurrentNodeId,
            LastTransitionId = baseSnapshot.LastTransitionId ?? waitGroup?.TransitionId,
            LastBoundaryReason = baseSnapshot.LastBoundaryReason ?? (waitGroup is null ? null : "external_result_required"),
            UpdatedAt = instance.LastActivityUtc ?? DateTimeOffset.UtcNow,
            AuditStepSequence = Math.Max(instance.Version, 1),
        };
        var selectedFrontierAction = TryGetNestedString(snapshot.Context, "plan_meta", "selected_frontier_action")
            ?? snapshot.NextFrontier?.FirstOrDefault()
            ?? "unspecified-frontier-action";
        var remainingTbrIds = instance.GetTransitionNodes().Values
            .OfType<ToBeRefinedTransition>()
            .Select(static transition => transition.Id)
            .Where(id => !string.Equals(id, tbrId, StringComparison.Ordinal))
            .ToArray();
        var promptArtifacts = AoPromptBuilder.BuildReplanPromptArtifacts(
            snapshot.Objective,
            snapshot,
            instance,
            selectedTbr,
            predecessorStateIds,
            selectedFrontierAction,
            remainingTbrIds);

        WritePromptPayload(
            writer,
            new AoPromptPayload(
                Command: "prompt-replan",
                PromptKind: "replan",
                PromptTemplateVersion: AoPromptBuilder.PromptTemplateVersion,
                Prompt: promptArtifacts.Prompt,
                Blocks: promptArtifacts.Blocks,
                AllowedNodeKinds: promptArtifacts.AllowedNodeKinds,
                AllowedCommandKinds: promptArtifacts.AllowedCommandKinds,
                ObjectiveFile: string.IsNullOrWhiteSpace(objectiveFile) ? null : Path.GetFullPath(objectiveFile),
                WorkflowFile: normalizedWorkflowFile,
                WorkflowInstanceFile: normalizedWorkflowFile,
                BoundaryReason: snapshot.LastBoundaryReason,
                PendingRequirements: snapshot.PendingRequirements,
                NextFrontier: snapshot.NextFrontier,
                HumanOrAgentHint: snapshot.HumanOrAgentHint,
                LastTransitionId: snapshot.LastTransitionId,
                SelectedFrontierAction: selectedFrontierAction,
                SelectedTbrId: selectedTbr.Id,
                SelectedTbrPredecessorStateIds: predecessorStateIds,
                SelectedTbrTargetNodeId: selectedTbr.TargetNodeId,
                SelectedTbrDesignNotes: selectedTbr.DesignNotes,
                RemainingTbrIds: remainingTbrIds,
                RequiresTerminalTbrPath: true));
        return 0;
    }

    public static async Task<int> HandleWorkflowScriptAsync(IReadOnlyList<string> args)
    {
        var requestedMode = (AoCliOptions.GetOption(args, "--mode") ?? "build").Trim().ToLowerInvariant();
        if (requestedMode == "export")
        {
            var exportInputFile = AoCliOptions.GetRequiredOption(args, "--input-file");
            var exportOutputFile = AoCliOptions.GetRequiredOption(args, "--output-file");
            if (new[] { "--script-file", "--base-workflow-file", "--verify-script", "--reference-workflow-file", "--verification-output-file", "--audit-output", "--workspace-root" }
                .Any(option => AoCliOptions.GetOption(args, option) is not null))
            {
                throw new InvalidOperationException("--mode export accepts only --input-file and --output-file.");
            }

            RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(exportOutputFile, "--output-file");
            CliFileInputGuard.RejectInlineContentOptions(
                args,
                "AO --workflow-script",
                "--script",
                "--script-content",
                "--script-text",
                "--input",
                "--input-json",
                "--input-content");
            var exportInputPath = CliFileInputGuard.RequireExistingFile(exportInputFile, "--input-file");
            CliFileInputGuard.RequireDifferentPaths(exportInputPath, "--input-file", exportOutputFile, "--output-file");
            var workflow = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(exportInputPath).ConfigureAwait(false));
            var generatedScript = WorkflowJsonToCSharpBuilderExporter.GenerateEditScript(workflow);
            await File.WriteAllTextAsync(exportOutputFile, generatedScript, new UTF8Encoding(false)).ConfigureAwait(false);
            Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, string>(StringComparer.Ordinal)
            {
                ["output_file"] = Path.GetFullPath(exportOutputFile),
                ["workflow_instance_id"] = workflow.InstanceId,
            }));
            return 0;
        }
        var scriptFile = AoCliOptions.GetRequiredOption(args, "--script-file");
        var inputFile = AoCliOptions.GetRequiredOption(args, "--input-file");
        var outputFile = AoCliOptions.GetRequiredOption(args, "--output-file");
        var mode = (AoCliOptions.GetOption(args, "--mode") ?? "build").Trim().ToLowerInvariant();
        var baseWorkflowFile = AoCliOptions.GetOption(args, "--base-workflow-file");
        var verifyScript = AoCliOptions.GetOption(args, "--verify-script");
        var referenceWorkflowFile = AoCliOptions.GetOption(args, "--reference-workflow-file");
        var verificationOutputFile = AoCliOptions.GetOption(args, "--verification-output-file");
        var auditOutput = AoCliOptions.GetOption(args, "--audit-output");
        var workspaceRoot = AoCliOptions.GetOption(args, "--workspace-root");

        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(outputFile, "--output-file");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);
        if (!string.IsNullOrWhiteSpace(verificationOutputFile))
        {
            RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(verificationOutputFile, "--verification-output-file");
        }

        if (!string.IsNullOrWhiteSpace(verifyScript)
            && (string.IsNullOrWhiteSpace(referenceWorkflowFile) || string.IsNullOrWhiteSpace(verificationOutputFile)))
        {
            throw new InvalidOperationException("--verify-script requires --reference-workflow-file and --verification-output-file.");
        }

        if (string.IsNullOrWhiteSpace(verifyScript)
            && (!string.IsNullOrWhiteSpace(referenceWorkflowFile) || !string.IsNullOrWhiteSpace(verificationOutputFile)))
        {
            throw new InvalidOperationException("--reference-workflow-file and --verification-output-file require --verify-script.");
        }

        CliFileInputGuard.RejectInlineContentOptions(
            args,
            "AO --workflow-script",
            "--script",
            "--script-content",
            "--script-text",
            "--input",
            "--input-json",
            "--input-content",
            "--base-workflow",
            "--base-workflow-json",
            "--verify-script-content",
            "--reference-workflow",
            "--reference-workflow-json");
        if (!string.Equals(mode, "build", StringComparison.Ordinal)
            && !string.Equals(mode, "edit", StringComparison.Ordinal))
        {
            throw new InvalidOperationException("--mode must be either 'build' or 'edit'.");
        }

        if (string.Equals(mode, "edit", StringComparison.Ordinal)
            && string.IsNullOrWhiteSpace(baseWorkflowFile))
        {
            throw new InvalidOperationException("--mode edit requires --base-workflow-file.");
        }

        CliFileInputGuard.RequireExistingFiles(
            ("--script-file", scriptFile),
            ("--input-file", inputFile),
            ("--base-workflow-file", baseWorkflowFile),
            ("--verify-script", verifyScript),
            ("--reference-workflow-file", referenceWorkflowFile));
        var input = JsonSerializer.Deserialize<WorkflowScriptInput>(
            await File.ReadAllTextAsync(inputFile).ConfigureAwait(false),
            WorkflowJsonSerializer.CreateDefaultOptions())
            ?? throw new InvalidOperationException("The workflow script input file must contain a JSON object.");
        if (string.IsNullOrWhiteSpace(input.RuntimeBinding))
        {
            input.RuntimeBinding = "dotnet-ao";
        }
        if (!string.Equals(input.RuntimeBinding, "dotnet-ao", StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script input runtimeBinding '{input.RuntimeBinding}' does not match the AO runtime.");
        }
        var cliRuntimeVersion = typeof(AoCommandHandlers).Assembly.GetCustomAttribute<System.Reflection.AssemblyInformationalVersionAttribute>()?.InformationalVersion?.Split('+', 2)[0]
            ?? typeof(AoCommandHandlers).Assembly.GetName().Version?.ToString()
            ?? string.Empty;
        if (!string.IsNullOrWhiteSpace(input.RuntimeVersion)
            && !string.Equals(input.RuntimeVersion, cliRuntimeVersion, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script input runtimeVersion '{input.RuntimeVersion}' does not match the AO runtime version '{cliRuntimeVersion}'.");
        }
        input.RuntimeVersion ??= cliRuntimeVersion;

        WorkflowInstance? baseWorkflow = null;
        if (mode == "edit")
        {
            baseWorkflow = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(baseWorkflowFile!).ConfigureAwait(false));
        }

        WorkflowScriptBindingPolicy.EnsureSupported(input.ScriptBinding);
        var isLua = WorkflowScriptBindingPolicy.IsLua(input.ScriptBinding);
        var host = new WorkflowScriptHost();
        var luaHost = isLua ? new LuaWorkflowScriptHost() : null;
        var execution = mode == "edit"
            ? isLua
                ? await luaHost!.ExecuteEditorAsync(scriptFile, baseWorkflow!, input).ConfigureAwait(false)
                : await host.ExecuteEditorAsync(scriptFile, baseWorkflow!, input).ConfigureAwait(false)
            : isLua
                ? await luaHost!.ExecuteBuilderAsync(scriptFile, input).ConfigureAwait(false)
                : await host.ExecuteBuilderAsync(scriptFile, input).ConfigureAwait(false);
        EnsureWorkflowScriptSucceeded(execution);
        var workflowJson = WorkflowJsonSerializer.Serialize(execution.Value!);
        var instance = WorkflowJsonSerializer.Deserialize(workflowJson);
        if (string.IsNullOrWhiteSpace(instance.RuntimeBinding))
        {
            throw new InvalidOperationException("Workflow script output must explicitly declare runtimeBinding.");
        }
        if (!string.Equals(instance.RuntimeBinding, input.RuntimeBinding, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script output runtimeBinding '{instance.RuntimeBinding}' does not match the AO runtime.");
        }
        if (string.IsNullOrWhiteSpace(instance.RuntimeVersion))
        {
            throw new InvalidOperationException("Workflow script output must explicitly declare runtimeVersion.");
        }
        if (!string.Equals(instance.RuntimeVersion, input.RuntimeVersion, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script output runtimeVersion '{instance.RuntimeVersion}' does not match the selected runtime version '{input.RuntimeVersion}'.");
        }

        ValidateWorkflowInstance(instance);
        WorkflowScriptVerificationResult? verification = null;
        if (!string.IsNullOrWhiteSpace(verifyScript))
        {
            var referenceJson = await File.ReadAllTextAsync(referenceWorkflowFile!).ConfigureAwait(false);
            var reference = WorkflowJsonSerializer.Deserialize(referenceJson);
            var schema = WorkflowSchemaDemoExporter.CreateSchemaContract();
            var model = new WorkflowModelReference
            {
                SchemaId = schema.SchemaId,
                SchemaVersion = schema.SchemaVersion,
                RuntimeBinding = input.RuntimeBinding,
                RuntimeVersion = input.RuntimeVersion,
                RootFields = schema.RootFields,
                NodeFields = schema.NodeFields,
                RequiredRootFields = schema.RequiredRootFields,
                RequiredNodeFields = schema.RequiredNodeFields,
                TransitionGroupFields = schema.TransitionGroupFields,
                RequiredTransitionGroupFields = schema.RequiredTransitionGroupFields,
                AllowedValues = schema.AllowedValues,
                ExpressionDefinitionFields = schema.ExpressionDefinitionFields,
                CommandParameterContracts = schema.CommandParameterContracts,
            };
            var builtInVerification = WorkflowScriptModelVerifier.Verify(
                instance,
                reference,
                model,
                workflowJson,
                referenceJson);
            var verificationExecution = isLua
                ? await luaHost!.ExecuteVerifierAsync(verifyScript, instance, reference, model).ConfigureAwait(false)
                : await host.ExecuteVerifierAsync(verifyScript, instance, reference, model).ConfigureAwait(false);
            EnsureWorkflowScriptSucceeded(verificationExecution);
            var scriptVerification = verificationExecution.Value!;
            verification = WorkflowScriptVerificationResultMerger.Merge(builtInVerification, scriptVerification);
            await WriteTextAtomicallyAsync(
                verificationOutputFile!,
                JsonSerializer.Serialize(verification, WorkflowJsonSerializer.CreateDefaultOptions())).ConfigureAwait(false);
            if (!verification.Passed)
            {
                throw new InvalidOperationException("Workflow script verification failed.");
            }
        }
        var auditArtifacts = await WriteCompileValidationArtifactsAsync(outputFile, auditOutput, workflowJson, workspaceRoot).ConfigureAwait(false);
        await WriteTextAtomicallyAsync(outputFile, workflowJson).ConfigureAwait(false);

        Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["status"] = "succeeded",
            ["mode"] = mode,
            ["base_workflow_file"] = baseWorkflowFile,
            ["entry_point"] = mode == "edit" ? "Edit" : "Build",
            ["runtime_binding"] = input.RuntimeBinding,
            ["script_file"] = Path.GetFullPath(scriptFile),
            ["input_file"] = Path.GetFullPath(inputFile),
            ["output_file"] = Path.GetFullPath(outputFile),
            ["model_validation"] = "passed",
            ["compile_validation"] = "passed",
            ["compile_audit_path"] = auditArtifacts.StepDirectory,
            ["audit_artifacts"] = auditArtifacts,
            ["verification"] = verification,
        }, WorkflowJsonSerializer.CreateDefaultOptions()));
        return 0;
    }

    private static void EnsureWorkflowScriptSucceeded<T>(WorkflowScriptExecution<T> execution)
    {
        if (execution.IsSuccess)
        {
            return;
        }

        throw new InvalidOperationException(
            $"Workflow script execution failed: {JsonSerializer.Serialize(execution.Feedback, WorkflowJsonSerializer.CreateDefaultOptions())}");
    }

    private static async Task WriteTextAtomicallyAsync(string targetPath, string content)
    {
        var directory = Path.GetDirectoryName(targetPath);
        if (string.IsNullOrWhiteSpace(directory))
        {
            throw new InvalidOperationException($"Workflow target file '{targetPath}' must have a parent directory.");
        }

        Directory.CreateDirectory(directory);
        var temporaryPath = Path.Combine(directory, $".{Path.GetFileName(targetPath)}.{Guid.NewGuid():N}.tmp");
        try
        {
            await File.WriteAllTextAsync(temporaryPath, content, new UTF8Encoding(false)).ConfigureAwait(false);
            File.Move(temporaryPath, targetPath, overwrite: true);
        }
        finally
        {
            if (File.Exists(temporaryPath))
            {
                File.Delete(temporaryPath);
            }
        }
    }

    public static async Task<int> HandleSchemaDemoOutputAsync(IReadOnlyList<string> args)
    {
        if (args.Count != 2 || !string.Equals(args[0], "--schema-demo-output", StringComparison.Ordinal))
        {
            throw new InvalidOperationException("--schema-demo-output accepts exactly one output directory.");
        }

        var outputDirectory = AoCliOptions.GetRequiredOption(args, "--schema-demo-output");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(outputDirectory, "--schema-demo-output");
        var runtimeVersion = typeof(AoCommandHandlers).Assembly.GetCustomAttribute<System.Reflection.AssemblyInformationalVersionAttribute>()?.InformationalVersion?.Split('+', 2)[0];
        var export = await WorkflowSchemaDemoExporter.WriteAsync(outputDirectory, "dotnet-ao", runtimeVersion).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(export, WorkflowJsonSerializer.CreateDefaultOptions(indented: false)));
        return 0;
    }

    public static async Task<int> HandleRunAsync(IReadOnlyList<string> args, Runtime.AoRuntimeService runtime, AoPropertyWriter writer)
    {
        if (AoCliOptions.GetOption(args, "--workflow-file") is not null)
        {
            return await HandleWorkflowFileRunAsync(args, writer).ConfigureAwait(false);
        }

        var objectiveFile = AoCliOptions.GetRequiredOption(args, "--objective-file");
        var contextFile = AoCliOptions.GetOption(args, "--context-file");
        var instanceFile = AoCliOptions.GetOption(args, "--instance-file");
        var sessionDirectory = AoCliOptions.GetRequiredOption(args, "--session-dir");
        var auditOutput = AoCliOptions.GetOption(args, "--audit-output");
        var workspaceRoot = AoCliOptions.GetOption(args, "--workspace-root");
        RuntimeArtifactPathGuard.EnsureSessionDirectoryOutsideSkillDirectory(sessionDirectory);
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);
        if (!string.IsNullOrWhiteSpace(instanceFile))
        {
            RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(instanceFile, "--instance-file");
        }

        CliFileInputGuard.RequireExistingFiles(("--objective-file", objectiveFile), ("--context-file", contextFile), ("--instance-file", instanceFile));
        var objective = await File.ReadAllTextAsync(objectiveFile).ConfigureAwait(false);
        var context = await LoadContextAsync(contextFile).ConfigureAwait(false);
        var payload = await runtime.RunAsync(
            objective,
            context,
            sessionDirectory,
            initialInstanceFile: string.IsNullOrWhiteSpace(instanceFile) ? null : Path.GetFullPath(instanceFile),
            auditOutputRoot: auditOutput,
            workspaceRoot: workspaceRoot).ConfigureAwait(false);

        WriteRunPayload(writer, payload);
        return AoExitCodeMapper.Map(payload.Status);
    }
    public static async Task<int> HandleResumeAsync(IReadOnlyList<string> args, Runtime.AoRuntimeService runtime, AoPropertyWriter writer)
    {
        if (AoCliOptions.GetOption(args, "--workflow-file") is not null)
        {
            return await HandleWorkflowFileResumeAsync(args, writer).ConfigureAwait(false);
        }

        if (args.Contains("--wait-for-ask", StringComparer.Ordinal)
            || args.Contains("--wait-timeout-seconds", StringComparer.Ordinal))
        {
            throw new InvalidOperationException("--wait-for-ask and --wait-timeout-seconds require --workflow-file resume.");
        }

        var sessionDirectory = AoCliOptions.GetRequiredOption(args, "--session-dir");
        var sessionId = AoCliOptions.GetRequiredOption(args, "--session-id");
        var resultFile = AoCliOptions.GetRequiredOption(args, "--result-file");
        var auditOutput = AoCliOptions.GetOption(args, "--audit-output");
        var workspaceRoot = AoCliOptions.GetOption(args, "--workspace-root");
        RuntimeArtifactPathGuard.EnsureSessionDirectoryOutsideSkillDirectory(sessionDirectory);
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);

        CliFileInputGuard.RequireExistingFiles(("--result-file", resultFile));
        var envelope = await LoadResumeEnvelopeAsync(resultFile).ConfigureAwait(false);
        if (envelope.ExecutionError is not null || envelope.WaitId is not null)
        {
            throw new InvalidOperationException("execution_error and wait_id are supported only for --workflow-file resume.");
        }

        var payload = await runtime.ResumeAsync(sessionDirectory, sessionId, envelope, auditOutputRoot: auditOutput, workspaceRoot: workspaceRoot).ConfigureAwait(false);

        WriteRunPayload(writer, payload);
        return AoExitCodeMapper.Map(payload.Status);
    }

    private static async Task<int> HandleWorkflowFileRunAsync(IReadOnlyList<string> args, AoPropertyWriter writer)
    {
        var workflowFile = AoCliOptions.GetRequiredOption(args, "--workflow-file");
        var operationId = AoCliOptions.GetOption(args, "--operation-id");
        EnsureOptionAbsent(args, "--objective-file", "run --workflow-file");
        EnsureOptionAbsent(args, "--session-dir", "run --workflow-file");
        EnsureOptionAbsent(args, "--session-id", "run --workflow-file");
        EnsureOptionAbsent(args, "--instance-file", "run --workflow-file");
        var contextFile = AoCliOptions.GetOption(args, "--context-file");
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile), ("--context-file", contextFile));
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        var context = await LoadContextAsync(contextFile).ConfigureAwait(false);
        var result = await new WorkflowFileExecutionService { ExpectedRuntimeBinding = "dotnet-ao" }.RunAsync(workflowFile, context, operationId: operationId).ConfigureAwait(false);
        return await WriteWorkflowFilePayloadAsync(writer, result).ConfigureAwait(false);
    }

    private static async Task<int> HandleWorkflowFileResumeAsync(IReadOnlyList<string> args, AoPropertyWriter writer)
    {
        var workflowFile = AoCliOptions.GetRequiredOption(args, "--workflow-file");
        var operationId = AoCliOptions.GetOption(args, "--operation-id");
        var resultFile = AoCliOptions.GetOption(args, "--result-file");
        var askId = AoCliOptions.GetOption(args, "--ask-id");
        var offlineSubmissionFile = AoCliOptions.GetOption(args, "--offline-submission-file");
        var waitForAsk = args.Contains("--wait-for-ask", StringComparer.Ordinal);
        var waitTimeoutSpecified = args.Contains("--wait-timeout-seconds", StringComparer.Ordinal);
        var waitOptions = AskScopedWaitOptions.FromInitialWaitSeconds(
            AoCliOptions.GetOptionalInt32Option(args, "--wait-timeout-seconds", AskScopedWaitOptions.DefaultInitialWaitTimeoutSeconds));
        EnsureOptionAbsent(args, "--session-dir", "resume --workflow-file");
        EnsureOptionAbsent(args, "--session-id", "resume --workflow-file");
        EnsureOptionAbsent(args, "--objective-file", "resume --workflow-file");
        EnsureOptionAbsent(args, "--context-file", "resume --workflow-file");
        EnsureOptionAbsent(args, "--instance-file", "resume --workflow-file");
        EnsureOptionAbsent(args, "--audit-output", "resume --workflow-file");
        EnsureOptionAbsent(args, "--workspace-root", "resume --workflow-file");
        var inputCount = new[] { resultFile, askId, offlineSubmissionFile }.Count(static value => !string.IsNullOrWhiteSpace(value));
        if (inputCount != 1)
        {
            throw new InvalidOperationException("resume --workflow-file requires exactly one of --result-file, --ask-id, or --offline-submission-file.");
        }

        if (waitForAsk && string.IsNullOrWhiteSpace(askId))
        {
            throw new InvalidOperationException("--wait-for-ask requires --ask-id.");
        }

        if (waitTimeoutSpecified && !waitForAsk)
        {
            throw new InvalidOperationException("--wait-timeout-seconds requires --wait-for-ask.");
        }

        if (operationId is not null && (askId is not null || offlineSubmissionFile is not null))
        {
            throw new InvalidOperationException("AskUser receipt resume uses its persisted operation ID; omit --operation-id.");
        }

        CliFileInputGuard.RequireExistingFiles(
            ("--workflow-file", workflowFile),
            ("--result-file", resultFile),
            ("--offline-submission-file", offlineSubmissionFile));
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        var service = new WorkflowFileExecutionService { ExpectedRuntimeBinding = "dotnet-ao" };
        WorkflowFileExecutionResult result;
        if (!string.IsNullOrWhiteSpace(askId))
        {
            result = waitForAsk
                ? await service.WaitForAskUserReceiptAndResumeAsync(workflowFile, askId, waitOptions).ConfigureAwait(false)
                : await service.ResumeFromAskUserReceiptAsync(workflowFile, askId).ConfigureAwait(false);
        }
        else if (!string.IsNullOrWhiteSpace(offlineSubmissionFile))
        {
            var json = await File.ReadAllTextAsync(offlineSubmissionFile).ConfigureAwait(false);
            var submission = JsonSerializer.Deserialize<AskScopedOfflineSubmission>(json, WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
                ?? throw new InvalidOperationException("Failed to deserialize the versioned offline AskUser submission.");
            result = await service.ResumeFromAskUserOfflineSubmissionAsync(workflowFile, submission).ConfigureAwait(false);
        }
        else
        {
            var envelope = await LoadResumeEnvelopeAsync(resultFile!).ConfigureAwait(false);
            result = await service.ResumeAsync(
                workflowFile,
                envelope.TransitionId,
                envelope.CorrelationKey,
                envelope.Payload,
                envelope.ResultId,
                operationId: operationId,
                executionError: envelope.ExecutionError,
                waitId: envelope.WaitId).ConfigureAwait(false);
        }

        return await WriteWorkflowFilePayloadAsync(writer, result).ConfigureAwait(false);
    }

    public static async Task<int> HandleWorkflowFileStatusAsync(IReadOnlyList<string> args, AoPropertyWriter writer)
    {
        var workflowFile = AoCliOptions.GetRequiredOption(args, "--workflow-file");
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile));
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        var result = await new WorkflowFileExecutionService().GetStatusAsync(workflowFile).ConfigureAwait(false);
        await WriteWorkflowFilePayloadAsync(writer, result).ConfigureAwait(false);
        return 0;
    }

    private static async Task<int> WriteWorkflowFilePayloadAsync(AoPropertyWriter writer, WorkflowFileExecutionResult result)
    {
        var summaryResult = await WorkflowFragmentReader.ReadAsync(result.WorkflowFile).ConfigureAwait(false);
        var status = result.Status.Status switch
        {
            WorkflowStatus.Succeeded => "completed",
            WorkflowStatus.Failed => "failed",
            WorkflowStatus.WaitingExternal => "blocked",
            _ => "active",
        };
        var stepKind = result.PendingStepKind?.ToString();
        var payload = new AoWorkflowFilePayload(
            status,
            result.WorkflowFile,
            result.EventLogFile,
            result.Status.InstanceId,
            result.Status.CurrentNodeId,
            stepKind,
            result.PendingTransitionId,
            result.ResultFile,
            result.RequiredInputs,
            summaryResult.Summary,
            result.Outcome.ErrorMessage,
            AskUserEndpoints: result.AskUserEndpoints,
            FanoutCancellationSignals: result.Status.FanoutCancellationSignals)
        {
            SkillHint = result.SkillHint,
            ContextFields = result.ContextFields,
            ContextFieldWarnings = result.ContextFieldWarnings,
            Diagnostic = status == "failed" ? new("COMMAND_FAILED") : null,
        };
        var kind = status switch
        {
            "completed" => "result",
            "failed" => "error",
            "active" => "progress",
            _ => "boundary",
        };
        writer.WriteAoProperty(new AoPropertyEnvelope(kind, DateTimeOffset.UtcNow, payload));
        return AoExitCodeMapper.Map(status);
    }

    private static void WriteRunPayload(AoPropertyWriter writer, AoControlPayload payload)
    {
        writer.WriteAoProperty(new AoPropertyEnvelope(
            "progress",
            DateTimeOffset.UtcNow,
            new AoProgressPayload(
                payload.Status,
                payload.SessionId,
                payload.WorkflowFile,
                payload.WorkflowInstanceFile,
                payload.EventLogFile,
                payload.CurrentNodeId,
                payload.BoundaryReason,
                payload.HumanOrAgentHint,
                payload.MustShowToUserFiles,
                payload.WorkflowLocationSummary,
                payload.AuditArtifacts)));

        if (payload.Status == "failed")
        {
            writer.WriteAoProperty(new AoPropertyEnvelope(
                "error",
                DateTimeOffset.UtcNow,
                new AoErrorPayload(
                    payload.SessionId,
                    payload.WorkflowFile,
                    payload.WorkflowInstanceFile,
                    payload.EventLogFile,
                    payload.Status,
                    payload.HumanOrAgentHint ?? "AO runtime failed.",
                    payload.ResultFile ?? string.Empty,
                    payload.MustShowToUserFiles,
                    payload.WorkflowLocationSummary,
                    payload.AuditArtifacts)));
            return;
        }

        writer.WriteAoProperty(new AoPropertyEnvelope(
            payload.Status == "completed" ? "result" : "boundary",
            DateTimeOffset.UtcNow,
            payload));
    }

    private static void WritePromptPayload(AoPropertyWriter writer, AoPromptPayload payload)
    {
        writer.WriteAoProperty(new AoPropertyEnvelope(
            "prompt",
            DateTimeOffset.UtcNow,
            payload));
    }

    internal static string RenderWorkflowInstanceMermaidForRuntime(WorkflowInstance instance)
        => RenderWorkflowInstanceMermaid(instance);

    internal static string RenderWorkflowInstanceHtmlForRuntime(WorkflowInstance instance)
        => RenderWorkflowInstanceHtml(instance);

    private static async Task<Dictionary<string, object?>> LoadContextAsync(string? contextFile)
    {
        if (string.IsNullOrWhiteSpace(contextFile))
        {
            return new Dictionary<string, object?>(StringComparer.Ordinal);
        }

        var json = await File.ReadAllTextAsync(contextFile).ConfigureAwait(false);
        return JsonSerializer.Deserialize<Dictionary<string, object?>>(json, WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
            ?? new Dictionary<string, object?>(StringComparer.Ordinal);
    }

    private static async Task<AoResumeEnvelope> LoadResumeEnvelopeAsync(string resultFile)
    {
        var json = await File.ReadAllTextAsync(resultFile).ConfigureAwait(false);
        return JsonSerializer.Deserialize<AoResumeEnvelope>(json, WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
            ?? throw new InvalidOperationException("Failed to deserialize resume envelope.");
    }

    private static async Task RegisterRuntimeWorkflowPointerAsync(string pointerFile, string instanceFile)
    {
        var payload = JsonSerializer.Serialize(
            new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["workflow_instance_file"] = Path.GetFullPath(instanceFile),
                ["updated_at"] = DateTimeOffset.UtcNow,
            },
            WorkflowJsonSerializer.CreateDefaultOptions(indented: true));

        var directory = Path.GetDirectoryName(pointerFile);
        if (!string.IsNullOrWhiteSpace(directory))
        {
            Directory.CreateDirectory(directory);
        }

        await File.WriteAllTextAsync(pointerFile, payload).ConfigureAwait(false);
    }

    private static string? TryGetContextString(IReadOnlyDictionary<string, object?> context, string key)
    {
        if (!context.TryGetValue(key, out var value) || value is null)
        {
            return null;
        }

        return value switch
        {
            string text => text,
            JsonElement { ValueKind: JsonValueKind.String } element => element.GetString(),
            _ => Convert.ToString(value),
        };
    }

    private static List<string> FindPredecessorStateIds(WorkflowInstance instance, string transitionId)
    {
        return instance.GetStateNodes().Values
            .Where(state => state.Groups.Any(group => group.TransitionIds.Any(id => string.Equals(id, transitionId, StringComparison.Ordinal))))
            .Select(static state => state.Id)
            .Distinct(StringComparer.Ordinal)
            .ToList();
    }

    private static string? TryGetNestedString(IReadOnlyDictionary<string, object?> source, string parentKey, string childKey)
    {
        if (!source.TryGetValue(parentKey, out var parentValue) || parentValue is null)
        {
            return null;
        }

        return parentValue switch
        {
            IDictionary<string, object?> dictionary when dictionary.TryGetValue(childKey, out var childValue) => childValue?.ToString(),
            IReadOnlyDictionary<string, object?> dictionary when dictionary.TryGetValue(childKey, out var childValue) => childValue?.ToString(),
            _ => null,
        };
    }

    private static void EnsureOptionAbsent(IReadOnlyList<string> args, string name, string commandName)
    {
        if (!string.IsNullOrWhiteSpace(AoCliOptions.GetOption(args, name)))
        {
            throw new InvalidOperationException($"Option '{name}' is not supported for '{commandName}'.");
        }
    }

    private static async Task<WorkflowAuditArtifacts> WritePlannerValidationArtifactsAsync(
        AoWorkflowSnapshot snapshot,
        string workflowFile,
        string? auditOutputRoot,
        string? workflowJsonOverride = null,
        string? workspaceRoot = null,
        string? compileFeedbackJson = null)
    {
        var workflowJson = workflowJsonOverride ?? await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false);
        var mermaid = AoWorkflowSnapshotVisualizer.RenderMermaid(snapshot);
        var html = AoWorkflowSnapshotVisualizer.RenderHtml(snapshot);
        var workflowId = Path.GetFileNameWithoutExtension(workflowFile);
        return await WorkflowAuditArtifactWriter.WriteAsync(
            string.IsNullOrWhiteSpace(workflowId) ? "ao-compile" : workflowId,
            Math.Max(snapshot.AuditStepSequence, 1),
            "compiled",
            workflowJson,
            mermaid,
            html,
            auditOutputRoot,
            analysisJson: null,
            dataflowJson: null,
            workspaceRoot: workspaceRoot,
            compileFeedbackJson: compileFeedbackJson).ConfigureAwait(false);
    }

    private static async Task<WorkflowAuditArtifacts> WriteCompileValidationArtifactsAsync(
        string workflowFile,
        string? auditOutputRoot,
        string workflowJson,
        string? workspaceRoot = null,
        ContextFieldCatalog? pinnedCatalog = null)
    {
        var workflowHash = ComputeSha256Hex(workflowJson);
        try
        {
            using var document = JsonDocument.Parse(workflowJson);
            if (document.RootElement.ValueKind != JsonValueKind.Object)
            {
                throw new JsonException("Workflow file must contain a single JSON object.");
            }

            var formattedWorkflowJson = WorkflowJsonSerializer.FormatForFileOutput(workflowJson);
            if (document.RootElement.TryGetProperty("nodes", out _))
            {
                var instance = WorkflowJsonSerializer.Deserialize(workflowJson);
                ContextFieldCatalog? contextFieldCatalog = null;
                string? contextFieldCatalogLoadError = null;
                try
                {
                    contextFieldCatalog = pinnedCatalog ?? (await WorkflowContextFieldCatalogLoader.ReadRequiredAsync(instance).ConfigureAwait(false)).Catalog;
                }
                catch (Exception exception) when (exception is IOException
                    or UnauthorizedAccessException
                    or InvalidOperationException
                    or ArgumentException
                    or System.Text.Json.JsonException)
                {
                    contextFieldCatalogLoadError = exception.Message;
                }
                var validation = AoWorkflowCompileValidator.ValidateWorkflowInstance(
                    instance,
                    contextFieldCatalog,
                    contextFieldCatalogLoadError,
                    requireContextFieldCatalog: true,
                    workflowFile: workflowFile);
                var feedback = CreateAoCompileFeedback(workflowFile, workflowHash, validation);
                var feedbackJson = JsonSerializer.Serialize(feedback, WorkflowJsonSerializer.CreateDefaultOptions());
                if (feedback.Status == "failed")
                {
                    var failure = await CreateAoCompileFailureExceptionAsync(
                        workflowFile,
                        GetCompileAuditWorkflowId(workflowFile, instance.InstanceId),
                        auditOutputRoot,
                        formattedWorkflowJson,
                        feedback,
                        string.Join(Environment.NewLine, validation.Diagnostics.Select(static diagnostic => $"[{diagnostic.RuleId}] {diagnostic.Message}")),
                        new InvalidOperationException("AO workflow instance validation failed.")).ConfigureAwait(false);
                    throw failure;
                }

                return await WriteWorkflowInstanceValidationArtifactsAsync(
                    instance,
                    workflowFile,
                    auditOutputRoot,
                    formattedWorkflowJson,
                    workspaceRoot,
                    feedbackJson).ConfigureAwait(false);
            }

            var snapshot = JsonSerializer.Deserialize<AoWorkflowSnapshot>(workflowJson, WorkflowJsonSerializer.CreateDefaultOptions())
                ?? throw new InvalidOperationException("Failed to deserialize workflow snapshot.");
            var snapshotValidation = AoWorkflowCompileValidator.ValidateWorkflowSnapshot(snapshot);
            var snapshotFeedback = CreateAoCompileFeedback(workflowFile, workflowHash, snapshotValidation);
            var snapshotFeedbackJson = JsonSerializer.Serialize(snapshotFeedback, WorkflowJsonSerializer.CreateDefaultOptions());
            if (snapshotFeedback.Status == "failed")
            {
                var failure = await CreateAoCompileFailureExceptionAsync(
                    workflowFile,
                    GetCompileAuditWorkflowId(workflowFile, null),
                    auditOutputRoot,
                    formattedWorkflowJson,
                    snapshotFeedback,
                    string.Join(Environment.NewLine, snapshotValidation.Diagnostics.Select(static diagnostic => $"[{diagnostic.RuleId}] {diagnostic.Message}")),
                    new InvalidOperationException("AO workflow snapshot validation failed.")).ConfigureAwait(false);
                throw failure;
            }

            return await WritePlannerValidationArtifactsAsync(
                snapshot,
                workflowFile,
                auditOutputRoot,
                formattedWorkflowJson,
                workspaceRoot,
                snapshotFeedbackJson).ConfigureAwait(false);
        }
        catch (AoCompileException)
        {
            throw;
        }
        catch (Exception exception) when (exception is JsonException or InvalidOperationException)
        {
            var parseFeedback = CreateAoParseCompileFeedback(workflowFile, workflowHash, exception);
            var failure = await CreateAoCompileFailureExceptionAsync(
                workflowFile,
                GetCompileAuditWorkflowId(workflowFile, null),
                auditOutputRoot,
                workflowJson,
                parseFeedback,
                exception.Message,
                exception).ConfigureAwait(false);
            throw failure;
        }
    }

    private static async Task<WorkflowAuditArtifacts> WriteWorkflowInstanceValidationArtifactsAsync(
        WorkflowInstance instance,
        string workflowFile,
        string? auditOutputRoot,
        string? workflowJsonOverride = null,
        string? workspaceRoot = null,
        string? compileFeedbackJson = null)
    {
        var workflowJson = workflowJsonOverride ?? WorkflowJsonSerializer.Serialize(instance);
        var mermaid = RenderWorkflowInstanceMermaid(instance);
        var html = RenderWorkflowInstanceHtml(instance);
        var workflowId = Path.GetFileNameWithoutExtension(workflowFile);
        var sequence = Math.Max(1, Math.Max(instance.Version, instance.History.Count));
        return await WorkflowAuditArtifactWriter.WriteAsync(
            string.IsNullOrWhiteSpace(workflowId) ? "ao-compile" : workflowId,
            sequence,
            "compiled",
            workflowJson,
            mermaid,
            html,
            auditOutputRoot,
            analysisJson: null,
            dataflowJson: null,
            workspaceRoot: workspaceRoot,
            compileFeedbackJson: compileFeedbackJson).ConfigureAwait(false);
    }


    private static WorkflowCompileFeedback CreateAoCompileFeedback(
        string workflowFile,
        string workflowHash,
        AoCompileValidationResult validation)
    {
        var feedback = validation.ToFeedback(
            "agent-orchestrator",
            "dotnet-ao",
            Path.GetFullPath(workflowFile),
            workflowHash);
        feedback.CandidatePath = Path.GetFullPath(workflowFile);
        feedback.CandidateHash = workflowHash;
        feedback.RuntimeIdentity = "Techne.Loom.AgentOrchestrator";
        feedback.RuntimeVersion = GetRuntimeVersion();
        return feedback;
    }

    private static WorkflowCompileFeedback CreateAoParseCompileFeedback(
        string workflowFile,
        string workflowHash,
        Exception exception)
    {
        var validation = new AoCompileValidationResult();
        validation.Add(
            "LOOM.COMPILE.PARSE",
            $"Workflow JSON could not be parsed: {TruncateForFeedback(exception.Message)}",
            Path.GetFullPath(workflowFile),
            "Fix the JSON syntax or workflow JSON root shape, then run compile again.",
            code: "LOOM.COMPILE.PARSE",
            category: "syntax",
            phase: "parse");
        foreach (var phase in AoCompileValidationResult.PhaseDefinitions.Skip(1))
        {
            var blockedBy = phase.Prerequisites.Where(validation.HasBlockingInPhase).ToArray();
            if (blockedBy.Length == 0)
            {
                blockedBy = ["parse"];
            }
            validation.AddBlockedPhase(phase.Name, blockedBy, "workflow JSON parsing failed");
        }

        return CreateAoCompileFeedback(workflowFile, workflowHash, validation);
    }

    private static async Task<AoCompileException> CreateAoCompileFailureExceptionAsync(
        string workflowFile,
        string workflowId,
        string? auditOutputRoot,
        string workflowJson,
        WorkflowCompileFeedback feedback,
        string message,
        Exception? cause)
    {
        var feedbackJson = JsonSerializer.Serialize(feedback, WorkflowJsonSerializer.CreateDefaultOptions());
        try
        {
            var auditArtifacts = await WorkflowAuditArtifactWriter.WriteCompileFailureAsync(
                workflowId,
                1,
                "compile-failed",
                workflowJson,
                feedbackJson,
                auditOutputRoot).ConfigureAwait(false);
            return new AoCompileException(message, feedback, auditArtifacts, cause);
        }
        catch (Exception auditException) when (auditException is not OperationCanceledException)
        {
            var auditMessage = string.IsNullOrWhiteSpace(message) ? "Workflow compile failed." : message;
            return new AoCompileException(
                $"{auditMessage} Compile failure audit could not be written: {auditException.Message}",
                feedback,
                null,
                auditException);
        }
    }

    private static string GetCompileAuditWorkflowId(string workflowFile, string? instanceId)
    {
        if (!string.IsNullOrWhiteSpace(instanceId))
        {
            return instanceId;
        }

        var fileName = Path.GetFileNameWithoutExtension(workflowFile);
        return string.IsNullOrWhiteSpace(fileName) ? "compile-failure" : $"compile-{fileName}";
    }

    private static string ComputeSha256Hex(string value)
        => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(value))).ToLowerInvariant();

    private static string GetRuntimeVersion()
        => typeof(AoCommandHandlers).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion?.Split('+', 2)[0]
            ?? typeof(AoCommandHandlers).Assembly.GetName().Version?.ToString()
            ?? string.Empty;

    private static string TruncateForFeedback(string? value)
    {
        var text = string.IsNullOrWhiteSpace(value) ? "unknown parse error" : value;
        return text.Length <= 2048 ? text : text[..2048] + "...";
    }


    private static void ValidatePlanContractsOrThrow(WorkflowInstance instance)
    {
        var diagnostics = PlanStepContractValidator.Validate(instance)
            .Select(static diagnostic => (diagnostic.Location, diagnostic.Message, diagnostic.Suggestion))
            .Concat(UserInputContractValidator.Validate(instance)
                .Select(static diagnostic => (diagnostic.Location, diagnostic.Message, diagnostic.Suggestion)))
            .ToArray();
        if (diagnostics.Length == 0)
        {
            return;
        }

        var message = string.Join(
            Environment.NewLine,
            diagnostics.Select(static diagnostic => $"[{diagnostic.Location}] {diagnostic.Message} {diagnostic.Suggestion}"));
        throw new InvalidOperationException(message);
    }

    private static void ValidateWorkflowInstance(WorkflowInstance instance)
    {
        var states = instance.GetStateNodes();
        var transitions = instance.GetTransitionNodes();

        ValidateStateReference(instance.StartNodeId, "startNodeId", states);
        ValidateStateReference(instance.CurrentNodeId, "currentNodeId", states);

        if (!string.IsNullOrWhiteSpace(instance.EndNodeId))
        {
            ValidateStateReference(instance.EndNodeId, "endNodeId", states);
        }

        ValidatePlanContractsOrThrow(instance);

        foreach (var state in states.Values)
        {
            if (string.IsNullOrWhiteSpace(state.WorkflowPhase))
            {
                throw new InvalidOperationException(
                    $"Workflow state '{state.Id}' must declare a non-empty workflowPhase so compile can place the node into the correct workflow swimlane/stage. Set workflowPhase to the overall workflow stage this node belongs to.");
            }

            foreach (var group in state.Groups)
            {
                foreach (var transitionId in group.TransitionIds)
                {
                    if (!transitions.TryGetValue(transitionId, out var transition))
                    {
                        throw new InvalidOperationException($"State '{state.Id}' references missing transition '{transitionId}'.");
                    }

                    if (!string.IsNullOrWhiteSpace(transition.TargetNodeId))
                    {
                        ValidateStateReference(transition.TargetNodeId, $"transition '{transition.Id}' targetNodeId", states);
                    }
                }
            }
        }
    }

    private static void ValidateStateReference(string? stateId, string fieldName, IReadOnlyDictionary<string, StateNode> states)
    {
        if (string.IsNullOrWhiteSpace(stateId))
        {
            throw new InvalidOperationException($"Workflow {fieldName} is required.");
        }

        if (!states.ContainsKey(stateId))
        {
            throw new InvalidOperationException($"Workflow {fieldName} '{stateId}' does not reference an existing state node.");
        }
    }

    private static string RenderWorkflowInstanceMermaid(WorkflowInstance instance)
    {
        var builder = new StringBuilder();
        builder.AppendLine("```mermaid");
        builder.AppendLine();
        builder.AppendLine("flowchart TD");

        var boundaryReason = TryGetMetadataString(instance.Context, "ao_runtime.last_boundary_reason");
        var pendingRequirements = TryGetMetadataStringList(instance.Context, "ao_runtime.pending_requirements");
        var nextFrontier = TryGetMetadataStringList(instance.Context, "ao_runtime.next_frontier");
        var humanHint = TryGetMetadataString(instance.Context, "ao_runtime.human_or_agent_hint");
        var workflowMode = InferAuditWorkflowMode(instance);

        builder.AppendLine($"    wf_meta[\"mode: {EscapeMermaidLabel(workflowMode)}\"]");
        if (!string.IsNullOrWhiteSpace(boundaryReason))
        {
            builder.AppendLine($"    wf_boundary[\"boundary: {EscapeMermaidLabel(boundaryReason)}\"]");
            builder.AppendLine("    wf_meta --- wf_boundary");
        }

        if (pendingRequirements.Count > 0)
        {
            builder.AppendLine($"    wf_requirements[\"pending: {EscapeMermaidLabel(string.Join(", ", pendingRequirements))}\"]");
            builder.AppendLine("    wf_meta --- wf_requirements");
        }

        if (nextFrontier.Count > 0)
        {
            builder.AppendLine($"    wf_frontier[\"frontier: {EscapeMermaidLabel(string.Join(" | ", nextFrontier))}\"]");
            builder.AppendLine("    wf_meta --- wf_frontier");
        }

        if (!string.IsNullOrWhiteSpace(humanHint))
        {
            builder.AppendLine($"    wf_hint[\"hint: {EscapeMermaidLabel(humanHint)}\"]");
            builder.AppendLine("    wf_meta --- wf_hint");
        }

        var states = instance.Nodes.Values.OfType<StateNode>().OrderBy(static state => state.Id, StringComparer.Ordinal).ToList();
        var transitions = instance.Nodes.Values
            .OfType<TransitionBase>()
            .ToDictionary(static transition => transition.Id, StringComparer.Ordinal);

        foreach (var state in states)
        {
            builder.AppendLine($"    {state.Id}[\"{state.Name}\"]");
        }

        foreach (var state in states)
        {
            foreach (var group in state.Groups)
            {
                foreach (var transitionId in group.TransitionIds)
                {
                    if (!transitions.TryGetValue(transitionId, out var transition) || string.IsNullOrWhiteSpace(transition.TargetNodeId))
                    {
                        continue;
                    }

                    builder.AppendLine($"    {state.Id} -->|{transition.Name}| {transition.TargetNodeId}");
                }
            }
        }

        if (!string.IsNullOrWhiteSpace(instance.CurrentNodeId))
        {
            builder.AppendLine($"    style {instance.CurrentNodeId} fill:#fff7ed,stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round");
        }

        builder.AppendLine("    style wf_meta fill:#eff6ff,stroke:#2563eb,stroke-width:2px");
        if (!string.IsNullOrWhiteSpace(boundaryReason))
        {
            builder.AppendLine("    style wf_boundary fill:#fef3c7,stroke:#d97706,stroke-width:1px");
        }
        if (pendingRequirements.Count > 0)
        {
            builder.AppendLine("    style wf_requirements fill:#ecfccb,stroke:#65a30d,stroke-width:1px");
        }
        if (nextFrontier.Count > 0)
        {
            builder.AppendLine("    style wf_frontier fill:#ede9fe,stroke:#7c3aed,stroke-width:1px");
        }
        if (!string.IsNullOrWhiteSpace(humanHint))
        {
            builder.AppendLine("    style wf_hint fill:#f3f4f6,stroke:#6b7280,stroke-width:1px");
        }

        builder.AppendLine();
        builder.AppendLine("```");
        return builder.ToString();
    }

    private static string RenderWorkflowInstanceHtml(WorkflowInstance instance)
    {
        var states = instance.Nodes.Values.OfType<StateNode>().OrderBy(static node => node.Id, StringComparer.Ordinal).ToList();
        var transitions = instance.Nodes.Values.OfType<TransitionBase>().OrderBy(static transition => transition.Id, StringComparer.Ordinal).ToList();
        var boundaryReason = TryGetMetadataString(instance.Context, "ao_runtime.last_boundary_reason");
        var pendingRequirements = TryGetMetadataStringList(instance.Context, "ao_runtime.pending_requirements");
        var nextFrontier = TryGetMetadataStringList(instance.Context, "ao_runtime.next_frontier");
        var humanHint = TryGetMetadataString(instance.Context, "ao_runtime.human_or_agent_hint");
        var workflowMode = InferAuditWorkflowMode(instance);
        var builder = new StringBuilder();
        builder.AppendLine("<html><body>");
        builder.AppendLine($"<h1>Workflow {WebUtility.HtmlEncode(instance.InstanceId)}</h1>");
        builder.AppendLine("<div class=\"wf-legend\">Legend</div>");
        builder.AppendLine("<h2>Audit Summary</h2>");
        builder.AppendLine("<table class=\"wf-summary\"><tbody>");
        builder.AppendLine($"<tr><th>Mode</th><td>{WebUtility.HtmlEncode(workflowMode)}</td></tr>");
        builder.AppendLine($"<tr><th>Current Node</th><td>{WebUtility.HtmlEncode(instance.CurrentNodeId)}</td></tr>");
        builder.AppendLine($"<tr><th>Boundary Reason</th><td>{WebUtility.HtmlEncode(boundaryReason ?? string.Empty)}</td></tr>");
        builder.AppendLine($"<tr><th>Pending Requirements</th><td>{WebUtility.HtmlEncode(string.Join(", ", pendingRequirements))}</td></tr>");
        builder.AppendLine($"<tr><th>Next Frontier</th><td>{WebUtility.HtmlEncode(string.Join(", ", nextFrontier))}</td></tr>");
        builder.AppendLine($"<tr><th>Hint</th><td>{WebUtility.HtmlEncode(humanHint ?? string.Empty)}</td></tr>");
        builder.AppendLine("</tbody></table>");

        foreach (var state in states)
        {
            var isActive = string.Equals(state.Id, instance.CurrentNodeId, StringComparison.Ordinal);
            var activeClass = isActive ? " wf-state-active" : string.Empty;
            var icon = isActive ? "&#128293; " : string.Empty;
            builder.AppendLine($"<section class=\"wf-state{activeClass}\">{icon}{WebUtility.HtmlEncode(state.Name)}</section>");
            builder.AppendLine($"<div>Wait={WebUtility.HtmlEncode(state.WaitBehavior.ToString())}</div>");
            foreach (var group in state.Groups)
            {
                builder.AppendLine($"<div>Group {WebUtility.HtmlEncode(group.Id)}</div>");
            }
        }

        builder.AppendLine("<h2>Transitions</h2>");
        builder.AppendLine("<table class=\"wf-transitions\"><thead><tr><th>Source</th><th>Transition</th><th>Target</th><th>Step kind</th><th>Guard</th></tr></thead><tbody>");
        foreach (var transition in transitions)
        {
            var sourceNames = states
                .Where(state => state.Groups.Any(group => group.TransitionIds.Any(id => string.Equals(id, transition.Id, StringComparison.Ordinal))))
                .Select(static state => state.Name)
                .OrderBy(static name => name, StringComparer.Ordinal);
            builder.AppendLine(
                $"<tr><td>{WebUtility.HtmlEncode(string.Join(", ", sourceNames))}</td><td>{WebUtility.HtmlEncode(transition.Name)}</td><td>{WebUtility.HtmlEncode(transition.TargetNodeId ?? string.Empty)}</td><td>{WebUtility.HtmlEncode(transition.StepKind.ToString())}</td><td>{WebUtility.HtmlEncode(transition.GuardExpression ?? string.Empty)}</td></tr>");
        }
        builder.AppendLine("</tbody></table>");

        builder.AppendLine("<h2>Context Keys</h2>");
        foreach (var key in instance.Context.Keys.OrderBy(static key => key, StringComparer.Ordinal))
        {
            builder.AppendLine($"<div>{WebUtility.HtmlEncode(key)}</div>");
        }

        builder.AppendLine("</body></html>");
        return builder.ToString();
    }

    private static string? TryGetMetadataString(IReadOnlyDictionary<string, object?> context, string key)
    {
        if (!context.TryGetValue(key, out var value) || value is null)
        {
            return null;
        }

        return value switch
        {
            JsonElement { ValueKind: JsonValueKind.String } jsonElement => jsonElement.GetString(),
            _ => value.ToString(),
        };
    }

    private static IReadOnlyList<string> TryGetMetadataStringList(IReadOnlyDictionary<string, object?> context, string key)
    {
        if (!context.TryGetValue(key, out var value) || value is null)
        {
            return [];
        }

        return value switch
        {
            IReadOnlyList<string> strings => strings.ToArray(),
            IEnumerable<object?> objects => objects.Select(static item => item?.ToString()).Where(static item => !string.IsNullOrWhiteSpace(item)).Cast<string>().ToArray(),
            JsonElement { ValueKind: JsonValueKind.Array } jsonElement => jsonElement.EnumerateArray().Select(static item => item.ToString()).Where(static item => !string.IsNullOrWhiteSpace(item)).ToArray(),
            _ => [],
        };
    }

    private static string InferAuditWorkflowMode(WorkflowInstance instance)
    {
        var transitionCount = instance.Nodes.Values.OfType<TransitionBase>().Count();
        var toBeRefinedCount = instance.Nodes.Values.OfType<ToBeRefinedTransition>().Count();
        var hasRichGraph = transitionCount > 1 || toBeRefinedCount > 1;
        return hasRichGraph ? "caller-authored-or-merged-runtime" : "minimal-sidecar-only";
    }

    private static string EscapeMermaidLabel(string value)
        => value.Replace("\\", "\\\\", StringComparison.Ordinal).Replace("\"", "'", StringComparison.Ordinal);

    private static void ValidateWorkflowSnapshot(AoWorkflowSnapshot snapshot)
    {
        if (string.IsNullOrWhiteSpace(snapshot.Objective))
        {
            throw new InvalidOperationException("Workflow snapshot objective is required.");
        }

        if (string.IsNullOrWhiteSpace(snapshot.Status))
        {
            throw new InvalidOperationException("Workflow snapshot status is required.");
        }

        if (string.IsNullOrWhiteSpace(snapshot.CurrentNodeId))
        {
            throw new InvalidOperationException("Workflow snapshot current_node_id is required.");
        }
    }
}
