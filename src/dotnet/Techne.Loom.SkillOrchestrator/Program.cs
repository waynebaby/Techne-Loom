using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Techne.Loom.Abstractions.TaskTracking;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.Documentation;
using Techne.Loom.Common.TaskTracking.Runtime;
using Techne.Loom.Common.Runtime;
using Techne.Loom.SkillOrchestrator.Analysis;
using Techne.Loom.SkillOrchestrator.Models;
using Techne.Loom.SkillOrchestrator.Runtime;
using Techne.Loom.SkillOrchestrator.TaskTracking;
using Techne.Loom.SkillOrchestrator.Validation;
using Techne.Loom.SkillOrchestrator.Visualizer;

return await SkillCli.RunAsync(args).ConfigureAwait(false);

internal static class SkillCli
{
    internal static WorkflowFragmentRuntime FragmentRuntime { get; } = new(
        "dotnet-so", GetRuntimeVersion(),
        (workflow, catalog) => WorkflowValidator.ValidateWithContextFieldCatalog(workflow, catalog).ThrowIfInvalid(),
        SupportsDescriptionEvidenceReuse: true);

    private static readonly WorkflowFragmentDesignCli FragmentDesign = new("skill", FragmentRuntime, CompileFragmentDesignAsync);
    private static readonly JsonSerializerOptions JsonOptions = CreateJsonOptions();
    private const int MaxCliTicksPerInvocation = 64;
    private const string FragmentLimitUsageText = "inspect-workflow-fragment and inspect-contract-fragment accept --max-bytes <n>; default: 262,144 bytes (256 KiB). Raise it with --max-bytes 524288.";
    private const string WorkflowJsonOutputUsageText = "compile and inspect-workflow return a saved workflow JSON file path and size instead of full JSON contents.";
    private const string UsageText = "Usage: loom skill --guide | --help | ask start --contract-file <path> | ask result --ask-id <id> | mcp stdio | mcp generate-config --output-file <path> [--format vscode|claude] [--server-name <name>] [--force] | --patch --patch-content-file <path> --patch-target <path> --from-line <n> --to-line <n> | --schema-demo-output <directory> | --workflow-script --mode build|edit|export --input-file <path> --output-file <path> [--script-file <path>] [--base-workflow-file <path>] [--audit-output <path>] | compile --workflow-file <path> [--audit-output <path>] | run --workflow-file <path> [--context-file <path>] [--operation-id <id>] [--audit-output <path>] | resume --workflow-file <path> (--result-file <path> | --ask-id <id> | --offline-submission-file <path>) [--operation-id <id>] [--audit-output <path>] | status --workflow-file <path> | inspect-workflow --workflow-file <path> | inspect-workflow-fragment --workflow-file <path> [--json-pointer <pointer>] | inspect-events --workflow-file <path> | ls <path>\ninspect-workflow-fragment returns summary metadata without --json-pointer; an explicit pointer returns a bounded fragment.\nWorkflow-script export reads a draft or unstarted workflow JSON from --input-file and writes an Edit C# starter to --output-file; the apphost handles JSON parsing and serialization; build/edit use --script-file and workflow-script inputs.";

    public static async Task<int> RunAsync(string[] args)
    {
        if (args.Length == 1 && string.Equals(args[0], "--ask-user-worker", StringComparison.Ordinal))
        {
            return await AskScopedWorkerCommand.RunFromStandardInputAsync().ConfigureAwait(false);
        }

        var tokens = args.ToList();

        if (tokens.Count >= 2

            && (string.Equals(tokens[0], "mcp", StringComparison.Ordinal)

                || string.Equals(tokens[0], "--mcp", StringComparison.Ordinal))

            && string.Equals(tokens[1], "generate-config", StringComparison.Ordinal))

        {

            try

            {

                return HandleMcpGenerateConfig(tokens.Skip(2).ToList());

            }

            catch (Exception ex)

            {

                await Console.Error.WriteLineAsync("SO MCP configuration generation failed: " + ex.Message).ConfigureAwait(false);

                return 2;

            }

        }



        if (tokens.Count >= 2
            && (string.Equals(tokens[0], "mcp", StringComparison.Ordinal)
                || string.Equals(tokens[0], "--mcp", StringComparison.Ordinal))
            && string.Equals(tokens[1], "stdio", StringComparison.Ordinal))
        {
            try
            {
                return await SoMcpEntrypoint.RunAsync(tokens.Skip(2).ToList()).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                await Console.Error.WriteLineAsync("SO MCP stdio failed: " + ex.Message).ConfigureAwait(false);
                return 2;
            }
        }
        try
        {
            if (tokens.Count == 0)
            {
                Console.Error.WriteLine(UsageText);
                Console.Error.WriteLine(FragmentLimitUsageText);
                return 1;
            }

            if (tokens[0] == "--guide")
            {
                return await HandleGuideAsync(tokens.Skip(1).ToList()).ConfigureAwait(false);
            }

            if (tokens[0] == "fragment-design" && (tokens.Contains("--help", StringComparer.Ordinal) || tokens.Contains("-h", StringComparer.Ordinal)))
            {
                Console.WriteLine(FragmentDesign.Usage);
                return 0;
            }

            if (tokens.Contains("--help", StringComparer.Ordinal) || tokens.Contains("-h", StringComparer.Ordinal))
            {
                Console.WriteLine(UsageText);
                Console.WriteLine(FragmentLimitUsageText);
                Console.WriteLine(WorkflowJsonOutputUsageText);
                Console.WriteLine("B+ diagnostic: inspect-contract-fragment --workflow-file <path> or --contract-file <path> --json-pointer <pointer> [--max-bytes <n>] [--max-array-items <n>] [--max-object-properties <n>] [--max-depth <n>]");
                Console.WriteLine("Standalone workflow-independent ask: ask start --contract-file <path> | ask result --ask-id <id> | ask wait --ask-id <id> [--wait-timeout-seconds <seconds>]");
                Console.WriteLine("Workflow AskUser wait: resume --workflow-file <path> --ask-id <id> --wait-for-ask [--wait-timeout-seconds <seconds>]");
                Console.WriteLine("Phase authoring: skeleton-check --workflow-file <path> --skeleton-file <path>");
                Console.WriteLine("phase-compile --workflow-file <path> --skeleton-file <path> --fragment-file <path> --phase-id <id> --output-file <path>");
                Console.WriteLine("merge --workflow-file <path> --skeleton-file <path> --result-file <path>... --output-file <path>");
                Console.WriteLine("Experimental SO fragment design: fragment-design start|status|edit|compose. Run fragment-design --help for inputs.");
                Console.WriteLine("impact --previous-workflow-file <path> --previous-skeleton-file <path> --candidate-workflow-file <path> --candidate-skeleton-file <path> --output-file <path>");
                return 0;
            }

            if (tokens[0] == "--patch")
            {
                return await HandlePatchAsync(tokens.Skip(1).ToList()).ConfigureAwait(false);
            }

            if (tokens[0] == "--workflow-script")
            {
                return await HandleWorkflowScriptAsync(tokens.Skip(1).ToList()).ConfigureAwait(false);
            }

            if (tokens[0] == "--schema-demo-output")
            {
                return await HandleSchemaDemoOutputAsync(tokens).ConfigureAwait(false);
            }

            if (tokens[0] is "run" or "resume" or "status")
            {
                WorkflowOutput.EnsureAvailable();
            }

            return tokens[0] switch
            {
                "ask" => await StandaloneAskCli.RunAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "compile" => await HandleCompileAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "skeleton-check" => await SoPhaseCommandHandlers.HandleSkeletonCheckAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "phase-compile" => await SoPhaseCommandHandlers.HandlePhaseCompileAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "merge" => await SoPhaseCommandHandlers.HandleMergeAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "impact" => await SoPhaseCommandHandlers.HandleImpactAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "fragment-design" => await FragmentDesign.RunAsync(tokens.Skip(1).ToArray()).ConfigureAwait(false),
                "copy-audit-step" => await HandleCopyAuditStepAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "run" => await HandleRunAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "resume" => await HandleResumeAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "status" => await HandleStatusAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "inspect-workflow" => await HandleInspectWorkflowAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "inspect-workflow-fragment" => await HandleInspectWorkflowFragmentAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "inspect-contract-fragment" => await HandleInspectContractFragmentAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "inspect-events" => await HandleInspectEventsAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "ls" => await HandleLsAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                _ => throw new InvalidOperationException($"Unknown command '{tokens[0]}'."),
            };
        }
        catch (Exception ex)
        {
            var writer = new XmlFragmentWriter(Console.Out);
            writer.WriteSoProperty(new SoPropertyEnvelope(
                "error",
                DateTimeOffset.UtcNow,
                await BuildTopLevelErrorPayloadAsync(ex, tokens).ConfigureAwait(false)));
            return 2;
        }
    }

    private static int HandleMcpGenerateConfig(IReadOnlyList<string> args)
    {
        var outputFile = GetOption(args, "--output-file");
        var format = GetOption(args, "--format") ?? "vscode";
        var serverName = GetOption(args, "--server-name");
        var force = args.Contains("--force", StringComparer.Ordinal);
        var identity = LoomRuntimeIdentity.FromCurrentProcess(
            LoomRuntimeProduct.SkillOrchestrator,
            typeof(SkillCli).Assembly);
        var result = McpConfigurationGenerator.GenerateForApphost(identity, outputFile, format, serverName, force);
        Console.WriteLine(JsonSerializer.Serialize(result, JsonOptions));
        return 0;
    }

    private static async Task<SkillErrorPayload> BuildTopLevelErrorPayloadAsync(Exception ex, IReadOnlyList<string> tokens)
    {
        var command = tokens.FirstOrDefault() ?? "unknown";
        var commandArgs = tokens.Count > 1 ? tokens.Skip(1).ToList() : [];
        var workflowFile = NormalizePathOrEmpty(GetOption(commandArgs, "--workflow-file"));
        var resultFile = NormalizePathOrEmpty(GetOption(commandArgs, "--result-file"));
        var eventLogFile = string.IsNullOrWhiteSpace(workflowFile) ? string.Empty : NormalizePathOrEmpty(GetEventsFile(workflowFile));
        var compileFailure = ex as SkillCompileException;
        var auditArtifacts = compileFailure?.AuditArtifacts
            ?? (ex is WorkflowAuditDeliveryException deliveryException ? deliveryException.AuditArtifacts : null);
        var compileFeedback = compileFailure?.CompileFeedback;
        var instanceId = string.Empty;
        string? caseId = null;
        string? runId = null;
        string? currentNodeId = null;
        var canResume = false;
        var freshInstanceRequired = false;
        var fanoutCancellationSignals = Array.Empty<FanoutCancellationSignal>();
        if (File.Exists(workflowFile))
        {
            try
            {
                await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
                var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false));
                instanceId = instance.InstanceId;
                caseId = instance.CaseId;
                runId = instance.RunId;
                currentNodeId = instance.CurrentNodeId;
                fanoutCancellationSignals = instance.FanoutCancellationSignals.ToArray();
                canResume = WorkflowResumePolicy.CanResume(instance);
                freshInstanceRequired = WorkflowResumePolicy.RequiresFreshInstance(instance);
            }
            catch (Exception)
            {
            }
        }

        return new SkillErrorPayload(
            workflowFile,
            instanceId,
            "failed",
            ex.Message,
            eventLogFile,
            BuildTopLevelMustShowToUserFiles(
                workflowFile,
                eventLogFile,
                resultFile,
                auditArtifacts?.MermaidDelivery?.WorkspaceMermaidFile,
                auditArtifacts?.MermaidDelivery?.WorkspaceHtmlFile,
                auditArtifacts?.MermaidFile,
                auditArtifacts?.HtmlFile,
                auditArtifacts?.WorkflowBackupFile,
                auditArtifacts?.CompileFeedbackFile,
                auditArtifacts?.SummaryFile,
                auditArtifacts?.AnalysisFile,
                auditArtifacts?.DataflowFile,
                auditArtifacts?.ReuseManifestFile),
            BuildTopLevelWorkflowLocationSummary(command, workflowFile),
            auditArtifacts,
            canResume,
            freshInstanceRequired,
            null,
            null,
            CurrentNodeId: currentNodeId,
            CaseId: caseId,
            RunId: runId,
            CompileFeedback: compileFeedback,
            FanoutCancellationSignals: fanoutCancellationSignals)
        {
            Diagnostic = WorkflowCliDiagnostics.FromException(ex, command),
        };
    }


    private static IReadOnlyList<string> BuildTopLevelMustShowToUserFiles(params string?[] candidates)
    {
        return candidates
            .Where(static candidate => !string.IsNullOrWhiteSpace(candidate))
            .Select(static candidate => candidate!)
            .Where(IsReadableFile)
            .Select(LocalFileUrl.FromPath)
            .Distinct(StringComparer.Ordinal)
            .ToArray();
    }

    private static string BuildTopLevelWorkflowLocationSummary(string command, string workflowFile)
    {
        if (!string.IsNullOrWhiteSpace(workflowFile))
        {
            return $"SO CLI failed during '{command}' while working from workflow '{workflowFile}'.";
        }

        return "SO CLI failed before a workflow render context was available.";
    }

    private static string NormalizePathOrEmpty(string? path)
        => string.IsNullOrWhiteSpace(path) ? string.Empty : Path.GetFullPath(path);

    private static async Task<int> HandleGuideAsync(IReadOnlyList<string> args)
    {
        if (args.Count > 0)
        {
            throw new ArgumentException("The --guide command accepts no additional arguments.");
        }

        var result = await DocumentationBundleInstaller.InstallAsync(
            typeof(SkillCli).Assembly,
            "guides/so-guide.md").ConfigureAwait(false);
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

    private static async Task<int> HandlePatchAsync(IReadOnlyList<string> args)
    {
        CliFileInputGuard.RejectInlineContentOptions(
            args,
            "SO --patch",
            "--patch-content",
            "--patch-text",
            "--replacement",
            "--replacement-text");
        var patchContentFile = GetRequiredOption(args, "--patch-content-file");
        var patchTarget = GetRequiredOption(args, "--patch-target");
        CliFileInputGuard.RequireExistingFiles(
            ("--patch-content-file", patchContentFile),
            ("--patch-target", patchTarget));
        var request = new TextFilePatchRequest(
            patchContentFile,
            patchTarget,
            GetRequiredInt32Option(args, "--from-line"),
            GetRequiredInt32Option(args, "--to-line"));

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

private static async Task<int> HandleWorkflowScriptAsync(IReadOnlyList<string> args)
    {
        var requestedMode = (GetOption(args, "--mode") ?? "build").Trim().ToLowerInvariant();
        if (requestedMode == "export")
        {
            var exportInputFile = GetRequiredOption(args, "--input-file");
            var exportOutputFile = GetRequiredOption(args, "--output-file");
            if (new[] { "--script-file", "--base-workflow-file", "--verify-script", "--reference-workflow-file", "--verification-output-file", "--audit-output", "--workspace-root" }
                .Any(option => GetOption(args, option) is not null))
            {
                throw new InvalidOperationException("--mode export accepts only --input-file and --output-file.");
            }

            RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(exportOutputFile, "--output-file");
            CliFileInputGuard.RejectInlineContentOptions(
                args,
                "SO --workflow-script",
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
        var scriptFile = GetRequiredOption(args, "--script-file");
        var inputFile = GetRequiredOption(args, "--input-file");
        var outputFile = GetRequiredOption(args, "--output-file");
        var mode = (GetOption(args, "--mode") ?? "build").Trim().ToLowerInvariant();
        var baseWorkflowFile = GetOption(args, "--base-workflow-file");
        var verifyScript = GetOption(args, "--verify-script");
        var referenceWorkflowFile = GetOption(args, "--reference-workflow-file");
        var verificationOutputFile = GetOption(args, "--verification-output-file");
        var auditOutput = GetOption(args, "--audit-output");
        var workspaceRoot = GetOption(args, "--workspace-root");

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
            "SO --workflow-script",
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
            JsonOptions)
            ?? throw new InvalidOperationException("The workflow script input file must contain a JSON object.");
        if (string.IsNullOrWhiteSpace(input.RuntimeBinding))
        {
            input.RuntimeBinding = "dotnet-so";
        }
        if (!string.Equals(input.RuntimeBinding, "dotnet-so", StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script input runtimeBinding '{input.RuntimeBinding}' does not match the SO runtime.");
        }
        var cliRuntimeVersion = typeof(SkillCli).Assembly.GetCustomAttribute<System.Reflection.AssemblyInformationalVersionAttribute>()?.InformationalVersion?.Split('+', 2)[0]
            ?? typeof(SkillCli).Assembly.GetName().Version?.ToString()
            ?? string.Empty;
        if (!string.IsNullOrWhiteSpace(input.RuntimeVersion)
            && !string.Equals(input.RuntimeVersion, cliRuntimeVersion, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script input runtimeVersion '{input.RuntimeVersion}' does not match the SO runtime version '{cliRuntimeVersion}'.");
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
            throw new InvalidOperationException($"Workflow script output runtimeBinding '{instance.RuntimeBinding}' does not match the SO runtime.");
        }
        if (string.IsNullOrWhiteSpace(instance.RuntimeVersion))
        {
            throw new InvalidOperationException("Workflow script output must explicitly declare runtimeVersion.");
        }
        if (!string.Equals(instance.RuntimeVersion, input.RuntimeVersion, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Workflow script output runtimeVersion '{instance.RuntimeVersion}' does not match the selected runtime version '{input.RuntimeVersion}'.");
        }

        (await WorkflowValidator.ValidateWithContextFieldCatalogAsync(instance, workflowFile: outputFile).ConfigureAwait(false)).ThrowIfInvalid();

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
                JsonSerializer.Serialize(verification, JsonOptions)).ConfigureAwait(false);
            if (!verification.Passed)
            {
                throw new InvalidOperationException("Workflow script verification failed.");
            }
        }
        var service = await CreateServiceForVisualizationAsync(instance).ConfigureAwait(false);
        var auditArtifacts = await WriteAuditArtifactsAsync(
            service,
            instance,
            outputFile,
            auditOutput,
            mode == "edit" ? "script-edited" : "script-built",
            workflowJson,
            workspaceRoot: workspaceRoot).ConfigureAwait(false);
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
        }, JsonOptions));
        return 0;
    }

    private static void EnsureWorkflowScriptSucceeded<T>(WorkflowScriptExecution<T> execution)
    {
        if (execution.IsSuccess)
        {
            return;
        }

        throw new InvalidOperationException(
            $"Workflow script execution failed: {JsonSerializer.Serialize(execution.Feedback, JsonOptions)}");
    }

    private static async Task<int> HandleSchemaDemoOutputAsync(IReadOnlyList<string> args)
    {
        if (args.Count != 2 || !string.Equals(args[0], "--schema-demo-output", StringComparison.Ordinal))
        {
            throw new InvalidOperationException("--schema-demo-output accepts exactly one output directory.");
        }

        var outputDirectory = GetRequiredOption(args, "--schema-demo-output");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(outputDirectory, "--schema-demo-output");
        var runtimeVersion = typeof(SkillCli).Assembly.GetCustomAttribute<System.Reflection.AssemblyInformationalVersionAttribute>()?.InformationalVersion?.Split('+', 2)[0];
        var export = await WorkflowSchemaDemoExporter.WriteAsync(outputDirectory, "dotnet-so", runtimeVersion).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(export, WorkflowJsonSerializer.CreateDefaultOptions(indented: false)));
        return 0;
    }
    private static async Task<int> HandleRunAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        var operationId = GetOption(args, "--operation-id");
        var contextFile = GetOption(args, "--context-file");
        var auditOutput = GetOption(args, "--audit-output");
        var workspaceRoot = GetOption(args, "--workspace-root");
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);
        workflowFile = CliFileInputGuard.RequireExistingFile(workflowFile, "--workflow-file");
        CliFileInputGuard.RequireExistingFiles(("--context-file", contextFile));
        await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
        var contextDelta = await LoadContextDeltaAsync(contextFile).ConfigureAwait(false);
        var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false));
        WorkflowFileExecutionService.EnsureRuntimeOwner(instance, "dotnet-so");
        CanonicalWorkflowFileStore.EnsureSkillFileName(instance, workflowFile);
        AskScopedSubmissionWorkflow.ValidateBoundaryHints(instance);
        var contextFieldCatalog = (await WorkflowContextFieldCatalogLoader.ReadRequiredAsync(instance).ConfigureAwait(false)).Catalog;
        contextFieldCatalog.ValidateContextValues(instance.Context, instance.ContractBinding?.Path ?? workflowFile);
        ContextFieldRuntimeValidator.ValidateContextDelta(contextFieldCatalog, instance.Context, contextDelta, workflowFile);
        var requestHash = operationId is null ? null : WorkflowOperationLedger.ComputeRequestHash(new { context = contextDelta });
        if (operationId is not null)
        {
            var operationRequest = await WorkflowOperationLedger.BeginRawAsync(workflowFile, operationId, "run", requestHash!).ConfigureAwait(false);
            if (operationRequest is not null)
            {
                var replay = JsonSerializer.Deserialize<PersistedCliOperationResult>(operationRequest, JsonOptions) ?? throw new InvalidOperationException("The persisted workflow operation result is invalid.");
                Console.Write(replay.Output);
                await WriteAskUserEndpointsAsync(workflowFile, new HashSet<string>(StringComparer.Ordinal), new XmlFragmentWriter(Console.Out)).ConfigureAwait(false);
                return replay.ExitCode;
            }
        }
        await MaterializeRuntimeIdentityIfNeededAsync(workflowFile).ConfigureAwait(false);
        using var bufferedOutput = operationId is null ? null : new StringWriter(System.Globalization.CultureInfo.InvariantCulture);
        var writer = new XmlFragmentWriter(bufferedOutput ?? Console.Out);
        var session = await LoadSessionAsync(workflowFile, writer, contextFieldCatalog).ConfigureAwait(false);
        var existingAskWaitIds = await GetActiveAskWaitIdsAsync(session.Service, session.InstanceId).ConfigureAwait(false);
        var auditReuseRequest = CreateAuditReuseRequest(args);
        var lastTick = await RunUntilBoundaryAsync(
            session.Service,
            session.InstanceId,
            workflowFile,
            contextFieldCatalog,
            writer,
            auditOutput,
            contextDelta,
            auditReuseRequest,
            workspaceRoot).ConfigureAwait(false);
        var completedInstance = await session.Service.GetInstanceAsync(session.InstanceId).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Workflow instance '{session.InstanceId}' was not found after execution.");
        contextFieldCatalog.ValidateContextValues(completedInstance.Context, workflowFile);
        await PersistSessionAsync(workflowFile, session.Service, session.InstanceId).ConfigureAwait(false);
        var exitCode = MapExitCode(lastTick.StatusProjection.Status, lastTick.Suspended, lastTick.Failed);
        if (operationId is not null)
        {
            var output = bufferedOutput?.ToString() ?? string.Empty;
            await WorkflowOperationLedger.CompleteRawAsync(workflowFile, operationId, "run", requestHash!, JsonSerializer.Serialize(new PersistedCliOperationResult(exitCode, output), JsonOptions)).ConfigureAwait(false);
            Console.Write(output);
        }
        var endpointWriter = operationId is null ? writer : new XmlFragmentWriter(Console.Out);
        await WriteAskUserEndpointsAsync(workflowFile, existingAskWaitIds, endpointWriter).ConfigureAwait(false);
        return exitCode;
    }

    private static async Task<int> HandleCompileAsync(IReadOnlyList<string> args)
    {
        var (workflowJsonFile, auditPath) = await CompileWorkflowAsync(args).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["status"] = "succeeded",
            ["workflow_json_file"] = workflowJsonFile,
            ["workflow_json_bytes"] = new FileInfo(workflowJsonFile).Length,
            ["compile_audit_path"] = auditPath,
        }));
        return 0;
    }

    private static async Task<string> CompileFragmentDesignAsync(string path, string? auditOutput, ContextFieldCatalog catalog)
    {
        var args = new List<string> { "--workflow-file", path };
        if (auditOutput is not null)
        {
            args.AddRange(["--audit-output", auditOutput]);
        }

        return (await CompileWorkflowAsync(args, catalog).ConfigureAwait(false)).AuditPath;
    }

    private static async Task<(string WorkflowJsonFile, string AuditPath)> CompileWorkflowAsync(
        IReadOnlyList<string> args, ContextFieldCatalog? catalog = null)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        var auditOutput = GetOption(args, "--audit-output");
        var workspaceRoot = GetOption(args, "--workspace-root");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);
        workflowFile = CliFileInputGuard.RequireExistingFile(workflowFile, "--workflow-file");
        await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
        EnsureOptionAbsent(args, "--description-file", "compile");
        EnsureOptionAbsent(args, "--context-file", "compile");

        var workflowJson = await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false);
        var workflowHash = ComputeSha256Hex(workflowJson);
        WorkflowInstance instance;
        try
        {
            instance = WorkflowJsonSerializer.Deserialize(workflowJson);
        }
        catch (Exception exception) when (exception is JsonException or InvalidOperationException)
        {
            var parseFeedback = CreateParseCompileFeedback(workflowFile, workflowHash, exception);
            var parseFailure = await CreateCompileFailureExceptionAsync(
                workflowFile,
                GetCompileAuditWorkflowId(workflowFile, null),
                auditOutput,
                workflowJson,
                parseFeedback,
                exception.Message,
                exception).ConfigureAwait(false);
            throw parseFailure;
        }

        var validation = catalog is null
            ? await WorkflowValidator.ValidateWithContextFieldCatalogAsync(instance, workflowFile: workflowFile).ConfigureAwait(false)
            : WorkflowValidator.ValidateWithContextFieldCatalog(instance, catalog, workflowFile);
        var compileFeedback = CreateWorkflowCompileFeedback(workflowFile, workflowHash, validation);
        var compileFeedbackJson = JsonSerializer.Serialize(compileFeedback, WorkflowJsonSerializer.CreateDefaultOptions(indented: true));
        var formattedWorkflowJson = WorkflowJsonSerializer.FormatForFileOutput(workflowJson);
        if (compileFeedback.Status == "failed")
        {
            var validationFailure = await CreateCompileFailureExceptionAsync(
                workflowFile,
                GetCompileAuditWorkflowId(workflowFile, instance.InstanceId),
                auditOutput,
                formattedWorkflowJson,
                compileFeedback,
                validation.ToDisplayString(),
                new WorkflowValidationException(validation)).ConfigureAwait(false);
            throw validationFailure;
        }

        var service = await CreateServiceForVisualizationAsync(instance).ConfigureAwait(false);
        var auditArtifacts = await WriteAuditArtifactsAsync(
            service,
            instance,
            workflowFile,
            auditOutput,
            "compiled",
            formattedWorkflowJson,
            compileFeedbackJson: compileFeedbackJson,
            compileFeedback: compileFeedback,
            workspaceRoot: workspaceRoot).ConfigureAwait(false);
        Console.Error.WriteLine($"Validation artifacts: {auditArtifacts.StepDirectory}");
        return (Path.GetFullPath(auditArtifacts.WorkflowBackupFile), Path.GetFullPath(auditArtifacts.StepDirectory));
    }


    private static WorkflowCompileFeedback CreateWorkflowCompileFeedback(
        string workflowFile,
        string workflowHash,
        WorkflowValidationResult validation)
    {
        var feedback = validation.ToFeedback(
            "skill-orchestrator",
            "dotnet-so",
            Path.GetFullPath(workflowFile),
            workflowHash);
        feedback.CandidatePath = Path.GetFullPath(workflowFile);
        feedback.CandidateHash = workflowHash;
        feedback.RuntimeIdentity = "Techne.Loom.SkillOrchestrator";
        feedback.RuntimeVersion = GetRuntimeVersion();
        return feedback;
    }

    private static WorkflowCompileFeedback CreateParseCompileFeedback(
        string workflowFile,
        string workflowHash,
        Exception exception)
    {
        var validation = new WorkflowValidationResult();
        validation.Add(
            "LOOM.COMPILE.PARSE",
            $"Workflow JSON could not be parsed: {TruncateForFeedback(exception.Message)}",
            Path.GetFullPath(workflowFile),
            "Fix the JSON syntax or workflow JSON root shape, then run compile again.",
            code: "LOOM.COMPILE.PARSE",
            category: "syntax",
            phase: "parse");
        foreach (var phase in WorkflowValidationResult.PhaseDefinitions.Skip(1))
        {
            var blockedBy = phase.Prerequisites.Where(validation.HasBlockingInPhase).ToArray();
            if (blockedBy.Length == 0)
            {
                blockedBy = ["parse"];
            }
            validation.AddBlockedPhase(phase.Name, blockedBy, "workflow JSON parsing failed");
        }

        var feedback = validation.ToFeedback(
            "skill-orchestrator",
            "dotnet-so",
            Path.GetFullPath(workflowFile),
            workflowHash);
        feedback.CandidatePath = Path.GetFullPath(workflowFile);
        feedback.CandidateHash = workflowHash;
        feedback.RuntimeIdentity = "Techne.Loom.SkillOrchestrator";
        feedback.RuntimeVersion = GetRuntimeVersion();
        return feedback;
    }

    private static async Task<SkillCompileException> CreateCompileFailureExceptionAsync(
        string workflowFile,
        string workflowId,
        string? auditOutput,
        string workflowJson,
        WorkflowCompileFeedback feedback,
        string message,
        Exception? cause)
    {
        var feedbackJson = JsonSerializer.Serialize(feedback, WorkflowJsonSerializer.CreateDefaultOptions(indented: true));
        try
        {
            var auditArtifacts = await WorkflowAuditArtifactWriter.WriteCompileFailureAsync(
                workflowId,
                1,
                "compile-failed",
                workflowJson,
                feedbackJson,
                auditOutput).ConfigureAwait(false);
            return new SkillCompileException(message, feedback, auditArtifacts, cause);
        }
        catch (Exception auditException) when (auditException is not OperationCanceledException)
        {
            var auditMessage = string.IsNullOrWhiteSpace(message)
                ? "Workflow compile failed."
                : message;
            return new SkillCompileException(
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

    internal static string GetRuntimeVersion()
        => typeof(SkillCli).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion?.Split('+', 2)[0]
            ?? typeof(SkillCli).Assembly.GetName().Version?.ToString()
            ?? string.Empty;

    private static string TruncateForFeedback(string? value)
    {
        var text = string.IsNullOrWhiteSpace(value) ? "unknown parse error" : value;
        return text.Length <= 2048 ? text : text[..2048] + "...";
    }


    private static async Task<int> HandleCopyAuditStepAsync(IReadOnlyList<string> args)
    {
        var sourceStep = GetRequiredOption(args, "--source-step");
        var workflowId = GetRequiredOption(args, "--workflow-id");
        var sequence = GetRequiredInt32Option(args, "--sequence");
        var action = GetRequiredOption(args, "--action");
        var auditOutput = GetRequiredOption(args, "--audit-output");
        var reason = GetRequiredOption(args, "--reason");
        var verifiedBy = GetRequiredOption(args, "--verified-by");
        var workspaceRoot = GetOption(args, "--workspace-root");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(sourceStep, "--source-step");
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);

        var artifacts = await WorkflowAuditArtifactWriter.CopyStepAsync(
            sourceStep,
            workflowId,
            sequence,
            action,
            auditOutput,
            reason,
            verifiedBy,
            workspaceRoot: workspaceRoot).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(artifacts, JsonOptions));
        return 0;
    }
    private static async Task<int> HandleResumeAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        var operationId = GetOption(args, "--operation-id");
        var resultFile = GetOption(args, "--result-file");
        var askId = GetOption(args, "--ask-id");
        var offlineSubmissionFile = GetOption(args, "--offline-submission-file");
        var waitForAsk = args.Contains("--wait-for-ask", StringComparer.Ordinal);
        var waitTimeoutSpecified = args.Contains("--wait-timeout-seconds", StringComparer.Ordinal);
        var waitOptions = AskScopedWaitOptions.FromInitialWaitSeconds(
            GetOptionalInt32Option(args, "--wait-timeout-seconds", AskScopedWaitOptions.DefaultInitialWaitTimeoutSeconds));
        var auditOutput = GetOption(args, "--audit-output");
        var workspaceRoot = GetOption(args, "--workspace-root");
        var inputCount = new[] { resultFile, askId, offlineSubmissionFile }.Count(static value => !string.IsNullOrWhiteSpace(value));
        if (inputCount != 1)
        {
            throw new InvalidOperationException("resume requires exactly one of --result-file, --ask-id, or --offline-submission-file.");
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

        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(auditOutput);
        RuntimeArtifactPathGuard.EnsureWorkspaceRootOutsideSkillDirectory(workspaceRoot);
        workflowFile = CliFileInputGuard.RequireExistingFile(workflowFile, "--workflow-file");
        CliFileInputGuard.RequireExistingFiles(
            ("--result-file", resultFile),
            ("--offline-submission-file", offlineSubmissionFile));
        AskScopedSubmissionStore? waitingSubmissionStore = null;
        if (waitForAsk)
        {
            waitingSubmissionStore = new AskScopedSubmissionStore();
            await waitingSubmissionStore.WaitForSubmittedSnapshotAsync(
                askId!,
                AskScopedConsumerKind.WorkflowNode,
                waitOptions).ConfigureAwait(false);
        }

        await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
        var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false));
        WorkflowFileExecutionService.EnsureRuntimeOwner(instance, "dotnet-so");
        CanonicalWorkflowFileStore.EnsureSkillFileName(instance, workflowFile);
        AskScopedSubmissionWorkflow.ValidateBoundaryHints(instance);
        var contextFieldCatalog = (await WorkflowContextFieldCatalogLoader.ReadRequiredAsync(instance).ConfigureAwait(false)).Catalog;
        contextFieldCatalog.ValidateContextValues(instance.Context, instance.ContractBinding?.Path ?? workflowFile);
        AskScopedSubmissionStore? submissionStore = waitingSubmissionStore;
        AskScopedResumeRequest? askRequest = null;
        SkillResumeEnvelope? envelope = null;
        if (!string.IsNullOrWhiteSpace(askId))
        {
            submissionStore ??= new AskScopedSubmissionStore();
            askRequest = await AskScopedSubmissionWorkflow.GetSubmittedReceiptAsync(submissionStore, askId).ConfigureAwait(false);
        }
        else if (!string.IsNullOrWhiteSpace(offlineSubmissionFile))
        {
            submissionStore = new AskScopedSubmissionStore();
            var offlineJson = await File.ReadAllTextAsync(offlineSubmissionFile).ConfigureAwait(false);
            var offlineSubmission = JsonSerializer.Deserialize<AskScopedOfflineSubmission>(offlineJson, JsonOptions)
                ?? throw new InvalidOperationException("Failed to deserialize the versioned offline AskUser submission.");
            askRequest = await AskScopedSubmissionWorkflow.SubmitOfflineAnswersAsync(instance, submissionStore, offlineSubmission).ConfigureAwait(false);
        }
        else
        {
            envelope = await LoadResumeEnvelopeAsync(resultFile!).ConfigureAwait(false);
            AskScopedSubmissionWorkflow.ValidateNoUnvalidatedAskUserResume(instance, envelope.TransitionId);
        }

        var transitionId = askRequest?.TransitionId ?? envelope!.TransitionId;
        var correlationKey = askRequest?.CorrelationKey ?? envelope?.CorrelationKey;
        var payload = askRequest?.Payload ?? envelope?.Payload;
        var resultId = askRequest is null ? envelope?.ResultId : null;
        if (askRequest is not null)
        {
            operationId = askRequest.OperationId;
        }

        var originalPayload = payload;
        var contextAdmission = ContextFieldRuntimeValidator.ValidateResumeProjection(
            instance,
            contextFieldCatalog,
            transitionId,
            payload,
            workflowFile,
            executionError: askRequest is null ? envelope!.ExecutionError : null);
        payload = contextAdmission.Payload;
        var contextFieldWarnings = contextAdmission.Warnings;
        var requestHash = operationId is null
            ? null
            : askRequest is null
                ? WorkflowOperationLedger.ComputeRequestHash(new
                {
                    envelope!.TransitionId,
                    envelope.CorrelationKey,
                    payload = originalPayload,
                    envelope.ResultId,
                    envelope.ExecutionError,
                    envelope.WaitId,
                })
                : WorkflowOperationLedger.ComputeRequestHash(new { transitionId, correlationKey, payload = originalPayload, resultId });
        if (operationId is not null)
        {
            var operationRequest = await WorkflowOperationLedger.BeginRawAsync(
                workflowFile,
                operationId,
                "resume",
                requestHash!,
                beforeStart: askRequest is null ? null : () => AskScopedSubmissionWorkflow.ValidateActiveWait(instance, askRequest)).ConfigureAwait(false);
            if (operationRequest is not null)
            {
                var replay = JsonSerializer.Deserialize<PersistedCliOperationResult>(operationRequest, JsonOptions) ?? throw new InvalidOperationException("The persisted workflow operation result is invalid.");
                if (askRequest is not null)
                {
                    await (submissionStore ?? throw new InvalidOperationException("The AskUser submission store is unavailable."))
                        .MarkAppliedAsync(askRequest.Launch.AskId, askRequest.Launch.MachineCapability, askRequest.ReceiptGeneration)
                        .ConfigureAwait(false);
                }

                Console.Write(replay.Output);
                await WriteAskUserEndpointsAsync(workflowFile, new HashSet<string>(StringComparer.Ordinal), new XmlFragmentWriter(Console.Out)).ConfigureAwait(false);
                return replay.ExitCode;
            }
        }

        using var bufferedOutput = operationId is null ? null : new StringWriter(System.Globalization.CultureInfo.InvariantCulture);
        var writer = new XmlFragmentWriter(bufferedOutput ?? Console.Out);
        var session = await LoadSessionAsync(workflowFile, writer, contextFieldCatalog).ConfigureAwait(false);
        var existingAskWaitIds = await GetActiveAskWaitIdsAsync(session.Service, session.InstanceId).ConfigureAwait(false);
        await session.Service.ResumeAsync(
            session.InstanceId,
            transitionId,
            correlationKey,
            payload,
            resultId,
            executionError: askRequest is null ? envelope!.ExecutionError : null,
            waitId: askRequest is null ? envelope!.WaitId : null).ConfigureAwait(false);
        var auditReuseRequest = CreateAuditReuseRequest(args);
        var lastTick = await RunUntilBoundaryAsync(
            session.Service,
            session.InstanceId,
            workflowFile,
            contextFieldCatalog,
            writer,
            auditOutput,
            auditReuseRequest: auditReuseRequest,
            workspaceRoot: workspaceRoot,
            contextFieldWarnings: contextFieldWarnings).ConfigureAwait(false);
        var completedInstance = await session.Service.GetInstanceAsync(session.InstanceId).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Workflow instance '{session.InstanceId}' was not found after resume.");
        contextFieldCatalog.ValidateContextValues(completedInstance.Context, workflowFile);
        await PersistSessionAsync(workflowFile, session.Service, session.InstanceId).ConfigureAwait(false);
        var exitCode = MapExitCode(lastTick.StatusProjection.Status, lastTick.Suspended, lastTick.Failed);
        if (operationId is not null)
        {
            var output = bufferedOutput?.ToString() ?? string.Empty;
            await WorkflowOperationLedger.CompleteRawAsync(workflowFile, operationId, "resume", requestHash!, JsonSerializer.Serialize(new PersistedCliOperationResult(exitCode, output), JsonOptions)).ConfigureAwait(false);
            Console.Write(output);
        }

        if (askRequest is not null)
        {
            await (submissionStore ?? throw new InvalidOperationException("The AskUser submission store is unavailable."))
                .MarkAppliedAsync(askRequest.Launch.AskId, askRequest.Launch.MachineCapability, askRequest.ReceiptGeneration)
                .ConfigureAwait(false);
        }

        var endpointWriter = operationId is null ? writer : new XmlFragmentWriter(Console.Out);
        await WriteAskUserEndpointsAsync(workflowFile, existingAskWaitIds, endpointWriter).ConfigureAwait(false);
        return exitCode;
    }

    private static async Task<HashSet<string>> GetActiveAskWaitIdsAsync(
        DefaultWorkflowTaskTrackingService service,
        string instanceId)
    {
        var instance = await service.GetInstanceAsync(instanceId).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Workflow instance '{instanceId}' was not found before execution.");
        var waitIds = new HashSet<string>(StringComparer.Ordinal);
        foreach (var waitGroup in AskScopedSubmissionWorkflow.GetActiveStructuredWaitGroups(instance))
        {
            if (waitGroup.GetNextPendingEntry() is { } entry)
            {
                waitIds.Add(entry.WaitId);
            }
        }

        return waitIds;
    }

    private static async Task WriteAskUserEndpointsAsync(
        string workflowFile,
        IReadOnlySet<string> existingWaitIds,
        XmlFragmentWriter writer)
    {
        var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false));
        CanonicalWorkflowFileStore.EnsureSkillFileName(instance, workflowFile);
        var endpoints = await AskScopedSubmissionWorkflow.StartWorkersForActiveWaitsAsync(instance, existingWaitIds).ConfigureAwait(false);
        if (endpoints.Count == 0)
        {
            return;
        }

        writer.WriteSoProperty(new SoPropertyEnvelope(
            "ask_user",
            DateTimeOffset.UtcNow,
            new SkillAskUserPayload(Path.GetFullPath(workflowFile), instance.InstanceId, endpoints)));
    }

    private static async Task<int> HandleStatusAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        workflowFile = CliFileInputGuard.RequireExistingFile(workflowFile, "--workflow-file");
        await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
        var writer = new XmlFragmentWriter(Console.Out);
        var session = await LoadSessionAsync(workflowFile, writer).ConfigureAwait(false);
        var status = await session.Service.GetStatusAsync(session.InstanceId).ConfigureAwait(false);
        var statusInstance = await session.Service.GetInstanceAsync(session.InstanceId).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Workflow instance '{session.InstanceId}' was not found.");
        writer.WriteSoProperty(new SoPropertyEnvelope(
            "status",
            DateTimeOffset.UtcNow,
            new SkillStatusPayload(workflowFile, status.InstanceId, MapPublicStatus(status.Status), status.CurrentNodeId, null, GetEventsFile(workflowFile), Array.Empty<string>(), BuildWorkflowLocationSummary(MapPublicStatus(status.Status), status.CurrentNodeId, null, null, renderChanged: false), CanResume: WorkflowResumePolicy.CanResume(statusInstance), FreshInstanceRequired: WorkflowResumePolicy.RequiresFreshInstance(statusInstance), CaseId: statusInstance.CaseId, RunId: statusInstance.RunId, FanoutCancellationSignals: statusInstance.FanoutCancellationSignals) { PendingWaits = WorkflowPendingWait.From(statusInstance) }));
        return 0;
    }

    private static async Task<int> HandleInspectWorkflowAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile));
        await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
        var fullPath = Path.GetFullPath(workflowFile);
        var fileInfo = new FileInfo(fullPath);
        Console.WriteLine(JsonSerializer.Serialize(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["status"] = "succeeded",
            ["workflow_json_file"] = fullPath,
            ["workflow_json_bytes"] = fileInfo.Length,
        }));
        return 0;
    }

    private static async Task<int> HandleInspectWorkflowFragmentAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        var operationId = GetOption(args, "--operation-id");
        var jsonPointer = GetOption(args, "--json-pointer");
        var limits = new WorkflowFragmentLimits(
            GetOptionalInt32Option(args, "--max-bytes", WorkflowFragmentLimits.Default.MaxBytes),
            GetOptionalInt32Option(args, "--max-array-items", WorkflowFragmentLimits.Default.MaxArrayItems),
            GetOptionalInt32Option(args, "--max-depth", WorkflowFragmentLimits.Default.MaxDepth))
        {
            MaxObjectProperties = GetOptionalInt32Option(args, "--max-object-properties", WorkflowFragmentLimits.Default.MaxObjectProperties),
        };
        RuntimeArtifactPathGuard.EnsureRuntimeWorkflowFileOutsideSkillDirectory(workflowFile);
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile));
        var result = await WorkflowFragmentReader.ReadAsync(workflowFile, jsonPointer, limits).ConfigureAwait(false);
        Console.WriteLine(JsonSerializer.Serialize(result with { OperationId = operationId }, JsonOptions));
        return 0;
    }

    private static async Task<int> HandleInspectContractFragmentAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetOption(args, "--workflow-file");
        var contractFile = GetOption(args, "--contract-file");
        var jsonPointer = GetOption(args, "--json-pointer") ?? string.Empty;
        if (string.IsNullOrWhiteSpace(workflowFile) == string.IsNullOrWhiteSpace(contractFile))
        {
            throw new InvalidOperationException("Provide exactly one of --workflow-file or --contract-file.");
        }

        var limits = new WorkflowFragmentLimits(
            GetOptionalInt32Option(args, "--max-bytes", WorkflowFragmentLimits.Default.MaxBytes),
            GetOptionalInt32Option(args, "--max-array-items", WorkflowFragmentLimits.Default.MaxArrayItems),
            GetOptionalInt32Option(args, "--max-depth", WorkflowFragmentLimits.Default.MaxDepth))
        {
            MaxObjectProperties = GetOptionalInt32Option(args, "--max-object-properties", WorkflowFragmentLimits.Default.MaxObjectProperties),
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
        Console.WriteLine(JsonSerializer.Serialize(result, JsonOptions));
        return 0;
    }

    private static async Task<int> HandleInspectEventsAsync(IReadOnlyList<string> args)
    {
        var workflowFile = GetRequiredOption(args, "--workflow-file");
        CliFileInputGuard.RequireExistingFiles(("--workflow-file", workflowFile));
        await using var workflowLock = await WorkflowFileLock.AcquireAsync(workflowFile).ConfigureAwait(false);
        var eventsFile = GetEventsFile(workflowFile);
        if (File.Exists(eventsFile))
        {
            Console.Write(await File.ReadAllTextAsync(eventsFile).ConfigureAwait(false));
        }

        return 0;
    }

    private static async Task<int> HandleLsAsync(IReadOnlyList<string> args)
    {
        var path = args.Count > 0 ? args[0] : Directory.GetCurrentDirectory();
        var temporaryDirectory = Path.Combine(Path.GetTempPath(), $"techne-loom-so-ls-{Guid.NewGuid():N}");
        Directory.CreateDirectory(temporaryDirectory);
        var workflowFile = Path.Combine(temporaryDirectory, "workflow.json");
        var contractFile = Path.Combine(temporaryDirectory, "contract.json");
        try
        {
            await File.WriteAllTextAsync(contractFile, CreateLsContextContractJson()).ConfigureAwait(false);
            var contractBinding = new ContractBinding
            {
                Path = Path.GetFileName(contractFile),
                AssetRootPath = temporaryDirectory,
            };
            await File.WriteAllTextAsync(workflowFile, WorkflowJsonSerializer.Serialize(CreateLsWorkflow(path, contractBinding))).ConfigureAwait(false);
            var writer = new XmlFragmentWriter(Console.Out);
            var session = await LoadSessionAsync(workflowFile, writer).ConfigureAwait(false);
            var lsInstance = await session.Service.GetInstanceAsync(session.InstanceId).ConfigureAwait(false)
                ?? throw new InvalidOperationException($"Workflow instance '{session.InstanceId}' was not found.");
            var contextFieldCatalog = (await WorkflowContextFieldCatalogLoader.ReadRequiredAsync(lsInstance).ConfigureAwait(false)).Catalog;
            var lastTick = await RunUntilBoundaryAsync(session.Service, session.InstanceId, workflowFile, contextFieldCatalog, writer, auditOutputRoot: null).ConfigureAwait(false);
            await PersistSessionAsync(workflowFile, session.Service, session.InstanceId).ConfigureAwait(false);
            return MapExitCode(lastTick.StatusProjection.Status, lastTick.Suspended, lastTick.Failed);
        }
        finally
        {
            if (Directory.Exists(temporaryDirectory))
            {
                Directory.Delete(temporaryDirectory, recursive: true);
            }
        }
    }

    private static async Task MaterializeRuntimeIdentityIfNeededAsync(string workflowFile)
    {
        var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false));
        CanonicalWorkflowFileStore.EnsureSkillFileName(instance, workflowFile);
        if (instance.Status != WorkflowStatus.ReadyToStart
            || !WorkflowIdentityContract.IsTemplateRunId(instance.RunId))
        {
            return;
        }

        instance.RunId = WorkflowIdentityContract.CreateRuntimeRunId();
        await WriteTextAtomicallyAsync(workflowFile, WorkflowJsonSerializer.Serialize(instance)).ConfigureAwait(false);
    }

    private static async Task<(DefaultWorkflowTaskTrackingService Service, string InstanceId)> LoadSessionAsync(string workflowFile, XmlFragmentWriter writer, ContextFieldCatalog? catalog = null)
    {
        var instance = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(workflowFile).ConfigureAwait(false));
        CanonicalWorkflowFileStore.EnsureSkillFileName(instance, workflowFile);
        var validation = catalog is null
            ? await WorkflowValidator.ValidateWithContextFieldCatalogAsync(instance, workflowFile: workflowFile).ConfigureAwait(false)
            : WorkflowValidator.ValidateWithContextFieldCatalog(instance, catalog, workflowFile);
        validation.ThrowIfInvalid();
        var service = await CreateServiceForVisualizationAsync(instance, writer, catalog).ConfigureAwait(false);
        return (service, instance.InstanceId);
    }

    private static async Task<DefaultWorkflowTaskTrackingService> CreateServiceForVisualizationAsync(WorkflowInstance instance, XmlFragmentWriter? writer = null, ContextFieldCatalog? catalog = null)
    {
        var store = new InMemoryInstanceStore();
        await store.LoadExistingAsync(instance).ConfigureAwait(false);

        var progress = new Progress<object>(payload =>
        {
            if (writer is null)
            {
                return;
            }

            switch (payload)
            {
                case CommandStreamStart streamStart:
                    writer.BeginWrappedExec(streamStart.CommandLine);
                    break;
                case CommandStreamChunk streamChunk:
                    writer.WriteExecutionStreamLine(streamChunk.Stream, streamChunk.Chunk);
                    break;
                case CommandStreamEnd:
                    writer.EndWrappedExec();
                    break;
            }
        });

        var evaluator = new CSharpExpressionEvaluator(instance.ExpressionBinding, catalog);
        var engine = new DefaultTaskTrackingEngine(store, expressionEvaluator: evaluator, commandProgress: progress);
        return new DefaultWorkflowTaskTrackingService(engine);
    }

    private static async Task<WorkflowTickResult> RunUntilBoundaryAsync(DefaultWorkflowTaskTrackingService service, string instanceId, string workflowFile, ContextFieldCatalog contextFieldCatalog, XmlFragmentWriter writer, string? auditOutputRoot, Dictionary<string, object?>? initialContextDelta = null, AuditReuseRequest? auditReuseRequest = null, string? workspaceRoot = null, IReadOnlyList<string>? contextFieldWarnings = null)
    {
        WorkflowTickResult tick;
        var contextDelta = initialContextDelta;
        var ticks = 0;
        do
        {
            tick = await service.StartOrAdvanceAsync(instanceId, contextDelta).ConfigureAwait(false);
            contextDelta = null;
            ticks++;

            if (ticks > MaxCliTicksPerInvocation)
            {
                var status = await service.CancelAsync(instanceId, "Execution step budget exceeded.").ConfigureAwait(false);
                var failedTick = new WorkflowTickResult(
                    instanceId,
                    Progressed: false,
                    Moved: false,
                    Suspended: false,
                    Failed: true,
                    NextNodeId: status.CurrentNodeId,
                    Version: status.Version,
                    Backoff: null,
                    ErrorMessage: "Execution step budget exceeded.",
                    StatusProjection: status);

                tick = failedTick;
                break;
            }

            if (tick.Progressed || tick.Moved)
            {
                var currentInstance = await service.GetInstanceAsync(instanceId).ConfigureAwait(false)
                    ?? throw new InvalidOperationException($"Workflow instance '{instanceId}' was not found during progress rendering.");
                var progressAuditArtifacts = await WriteAuditArtifactsAsync(service, currentInstance, workflowFile, auditOutputRoot, "progress", auditReuseRequest: auditReuseRequest, workspaceRoot: workspaceRoot).ConfigureAwait(false);
                writer.WriteSoProperty(new SoPropertyEnvelope(
                    "progress",
                    DateTimeOffset.UtcNow,
                    new SkillProgressPayload(
                        workflowFile,
                        currentInstance.InstanceId,
                        MapPublicStatus(tick.StatusProjection.Status),
                        currentInstance.CurrentNodeId,
                        tick.NextNodeId,
                        GetEventsFile(workflowFile),
                        BuildMustShowToUserFiles(progressAuditArtifacts),
                        BuildWorkflowLocationSummary(MapPublicStatus(tick.StatusProjection.Status), currentInstance.CurrentNodeId, tick.NextNodeId, null, renderChanged: !string.Equals(progressAuditArtifacts.ArtifactOrigin, "verified-copy", StringComparison.Ordinal)),
                        progressAuditArtifacts,
                        CaseId: currentInstance.CaseId,
                        RunId: currentInstance.RunId,
                        FanoutCancellationSignals: currentInstance.FanoutCancellationSignals) { PendingWaits = WorkflowPendingWait.From(currentInstance) }));
            }
        }
        while (tick.Progressed && !tick.Suspended && !tick.Failed && tick.StatusProjection.Status != WorkflowStatus.Succeeded);

        var instance = await service.GetInstanceAsync(instanceId).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Workflow instance '{instanceId}' was not found after execution.");

        if (tick.Failed || tick.StatusProjection.Status == WorkflowStatus.Failed)
        {
            var errorAuditArtifacts = await WriteAuditArtifactsAsync(service, instance, workflowFile, auditOutputRoot, "failed", auditReuseRequest: auditReuseRequest, workspaceRoot: workspaceRoot).ConfigureAwait(false);
            writer.WriteSoProperty(new SoPropertyEnvelope(
                "error",
                DateTimeOffset.UtcNow,
                new SkillErrorPayload(
                    workflowFile,
                    instance.InstanceId,
                    "failed",
                    tick.ErrorMessage ?? "Workflow execution failed.",
                    GetEventsFile(workflowFile),
                    BuildMustShowToUserFiles(errorAuditArtifacts),
                    BuildWorkflowLocationSummary("failed", instance.CurrentNodeId, null, null, renderChanged: !string.Equals(errorAuditArtifacts.ArtifactOrigin, "verified-copy", StringComparison.Ordinal)),
                    errorAuditArtifacts,
                    CanResume: WorkflowResumePolicy.CanResume(instance),
                    FreshInstanceRequired: WorkflowResumePolicy.RequiresFreshInstance(instance),
                    GateEvaluation: instance.LastGateEvaluation,
                    ProjectionContract: BuildProjectionContract(GetActiveTransition(instance)),
                    CurrentNodeId: instance.CurrentNodeId,
                    CaseId: instance.CaseId,
                    RunId: instance.RunId,
                    FanoutCancellationSignals: instance.FanoutCancellationSignals,
                    ContextFieldWarnings: contextFieldWarnings)));
        }
        else if (tick.Suspended || tick.StatusProjection.Status != WorkflowStatus.Succeeded)
        {
            var boundaryPayload = CreateBoundaryPayload(workflowFile, instance, contextFieldCatalog, GetEventsFile(workflowFile), tick.Suspended ? null : "No progress was possible for the current workflow state.", contextFieldWarnings);
            var boundaryAuditArtifacts = await WriteAuditArtifactsAsync(service, instance, workflowFile, auditOutputRoot, $"blocked-{boundaryPayload.CurrentStepKind ?? "boundary"}", auditReuseRequest: auditReuseRequest, workspaceRoot: workspaceRoot).ConfigureAwait(false);
            writer.WriteSoProperty(new SoPropertyEnvelope(
                "boundary",
                DateTimeOffset.UtcNow,
                boundaryPayload with
                {
                    MustShowToUserFiles = BuildMustShowToUserFiles(boundaryAuditArtifacts),
                    WorkflowLocationSummary = BuildWorkflowLocationSummary("blocked", boundaryPayload.CurrentNodeId, null, boundaryPayload.CurrentStepKind, renderChanged: !string.Equals(boundaryAuditArtifacts.ArtifactOrigin, "verified-copy", StringComparison.Ordinal)),
                    AuditArtifacts = boundaryAuditArtifacts,
                }));
        }
        else
        {
            var resultAuditArtifacts = await WriteAuditArtifactsAsync(service, instance, workflowFile, auditOutputRoot, "completed", auditReuseRequest: auditReuseRequest, workspaceRoot: workspaceRoot).ConfigureAwait(false);
            writer.WriteSoProperty(new SoPropertyEnvelope(
                "result",
                DateTimeOffset.UtcNow,
                new SkillResultPayload(
                    workflowFile,
                    instance.InstanceId,
                    MapPublicStatus(tick.StatusProjection.Status),
                    instance.CurrentNodeId,
                    instance.Context,
                    GetEventsFile(workflowFile),
                    BuildMustShowToUserFiles(resultAuditArtifacts),
                    BuildWorkflowLocationSummary(MapPublicStatus(tick.StatusProjection.Status), instance.CurrentNodeId, null, null, renderChanged: !string.Equals(resultAuditArtifacts.ArtifactOrigin, "verified-copy", StringComparison.Ordinal)),
                    resultAuditArtifacts,
                    CanResume: WorkflowResumePolicy.CanResume(instance),
                    FreshInstanceRequired: WorkflowResumePolicy.RequiresFreshInstance(instance),
                    CaseId: instance.CaseId,
                    RunId: instance.RunId,
                    FanoutCancellationSignals: instance.FanoutCancellationSignals,
                    ContextFieldWarnings: contextFieldWarnings) { PendingWaits = WorkflowPendingWait.From(instance) }));
        }

        return tick;
    }

    private static SkillBoundaryPayload CreateBoundaryPayload(string workflowFile, WorkflowInstance instance, ContextFieldCatalog contextFieldCatalog, string eventsFile, string? overrideSkillHint = null, IReadOnlyList<string>? contextFieldWarnings = null)
    {
        var waitGroup = GetNextPendingWaitGroup(instance);
        var transition = waitGroup is not null && instance.Nodes.TryGetValue(waitGroup.TransitionId, out var node)
            ? node as TransitionBase
            : null;

        return new SkillBoundaryPayload(
            workflowFile,
            instance.InstanceId,
            "blocked",
            instance.CurrentNodeId,
            transition?.StepKind.ToString(),
            AskScopedSubmissionWorkflow.CreatePendingBoundaryHint(instance, transition, overrideSkillHint ?? transition?.Description ?? transition?.Name),
            ExtractMemoryForNextStep(instance.Context),
            ExtractRequiredInputs(transition),
            eventsFile,
            Array.Empty<string>(),
            BuildWorkflowLocationSummary("blocked", instance.CurrentNodeId, null, transition?.StepKind.ToString(), renderChanged: false),
            null,
            CanResume: instance.Status == WorkflowStatus.WaitingExternal && instance.ActiveWaitGroups.Count > 0,
            FreshInstanceRequired: false,
            GateEvaluation: instance.LastGateEvaluation,
            ProjectionContract: BuildProjectionContract(transition),
            CaseId: instance.CaseId,
            RunId: instance.RunId,
            FanoutCancellationSignals: instance.FanoutCancellationSignals,
            ContextFields: ContextFieldWeaveOutMetadataBuilder.Build(instance, contextFieldCatalog, transition),
            ContextFieldWarnings: contextFieldWarnings) { PendingWaits = WorkflowPendingWait.From(instance) };
    }

    private static async Task<WorkflowAuditArtifacts> WriteAuditArtifactsAsync(
        DefaultWorkflowTaskTrackingService service,
        WorkflowInstance instance,
        string workflowFile,
        string? auditOutputRoot,
        string action,
        string? workflowJsonOverride = null,
        string? compileFeedbackJson = null,
        WorkflowCompileFeedback? compileFeedback = null,
        AuditReuseRequest? auditReuseRequest = null,
        string? workspaceRoot = null)
    {
        var workflowJson = workflowJsonOverride ?? WorkflowJsonSerializer.Serialize(instance);
        var sequence = Math.Max(1, Math.Max(instance.Version, instance.History.Count));
        var mermaid = await service.GetVisualAsync(instance.InstanceId, WorkflowInstanceVisualizerType.Mermaid).ConfigureAwait(false);
        var mermaidAppendixMarkdown = new WorkflowBusinessSummaryMarkdownRenderer().Render(instance);
        var analysis = new SkillWorkflowAnalyzer().Analyze(instance);
        var html = compileFeedback is null
            ? await service.GetVisualAsync(instance.InstanceId, WorkflowInstanceVisualizerType.Html).ConfigureAwait(false)
            : new WorkflowCompileAuditHtmlRenderer().Render(instance, compileFeedback, analysis);
        var analysisJson = JsonSerializer.Serialize(analysis, JsonOptions);
        var dataflowJson = JsonSerializer.Serialize(analysis.Dataflow, JsonOptions);
        if (auditReuseRequest is not null && !auditReuseRequest.Consumed)
        {
            var reused = await WorkflowAuditArtifactWriter.CopyStepAsync(
                auditReuseRequest.SourceStepDirectory,
                instance.InstanceId,
                sequence,
                action,
                auditOutputRoot,
                auditReuseRequest.Reason,
                auditReuseRequest.VerifiedBy,
                expectedWorkflowJson: workflowJson,
                analysisJsonOverride: analysisJson,
                dataflowJsonOverride: dataflowJson,
                mermaidMarkdownOverride: mermaid,
                htmlOverride: html,
                workspaceRoot: workspaceRoot,
                mermaidAppendixMarkdownOverride: mermaidAppendixMarkdown).ConfigureAwait(false);
            auditReuseRequest.Consumed = true;
            return reused;
        }

        return await WorkflowAuditArtifactWriter.WriteAsync(
            instance.InstanceId,
            sequence,
            action,
            workflowJson,
            mermaid,
            html,
            auditOutputRoot,
            analysisJson,
            dataflowJson: dataflowJson,
            ct: default,
            workspaceRoot: workspaceRoot,
            compileFeedbackJson: compileFeedbackJson,
            mermaidAppendixMarkdown: mermaidAppendixMarkdown).ConfigureAwait(false);
    }


    private static IReadOnlyList<string> ExtractRequiredInputs(TransitionBase? transition)
    {
        var parameterKey = HandoffParameterName("requiredInputs");
        if (transition is not CommandTransition commandTransition || commandTransition.Command.Parameters?.TryGetValue(parameterKey, out var value) != true || value is not IEnumerable<object?> items)
        {
            return Array.Empty<string>();
        }

        return items.OfType<string>().Where(static key => !string.IsNullOrWhiteSpace(key)).ToArray();
    }

    private static PendingWaitGroup? GetNextPendingWaitGroup(WorkflowInstance instance)
        => instance.ActiveWaitGroups.FirstOrDefault(group => group.GetNextPendingEntry() is not null)
            ?? instance.ActiveWaitGroups.FirstOrDefault();

    private static TransitionBase? GetActiveTransition(WorkflowInstance instance)
    {
        var waitGroup = GetNextPendingWaitGroup(instance);
        return waitGroup is not null && instance.Nodes.TryGetValue(waitGroup.TransitionId, out var node)
            ? node as TransitionBase
            : null;
    }

    private static IReadOnlyDictionary<string, object?> BuildProjectionContract(TransitionBase? transition)
    {
        var parameters = transition is CommandTransition commandTransition
            ? commandTransition.Command.Parameters
            : null;
        var policy = HandoffProjectionPolicy();
        return new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["required_inputs"] = ExtractRequiredInputs(transition),
            ["resume_output_key"] = GetParameterString(parameters, HandoffParameterName(policy, "resumeOutputKey")),
            ["output_path"] = transition?.OutputPath,
            ["projection_mode"] = GetParameterString(parameters, HandoffParameterName(policy, "projectionMode")),
        };
    }

    private static JsonElement HandoffProjectionPolicy()
        => WorkflowPolicy.Section("handoff").GetProperty("projection");

    private static string HandoffParameterName(string ruleName)
        => HandoffParameterName(HandoffProjectionPolicy(), ruleName);

    private static string HandoffParameterName(JsonElement projection, string ruleName)
    {
        var path = projection.GetProperty(ruleName).GetString() ?? throw new InvalidOperationException($"Handoff policy '{ruleName}' path is missing.");
        return path.Split('/', StringSplitOptions.RemoveEmptyEntries).Last();
    }

    private static string? GetParameterString(IReadOnlyDictionary<string, object?>? parameters, string key)
    {
        return parameters?.TryGetValue(key, out var value) == true && value is not null
            ? Convert.ToString(value)
            : null;
    }
    private static object ExtractMemoryForNextStep(IReadOnlyDictionary<string, object?> context)
    {
        var policy = WorkflowPolicy.Section("handoff").GetProperty("memoryForNextStep");
        var fragments = policy.GetProperty("contextKeyContainsAny").EnumerateArray().Select(static item => item.GetString()).Where(static item => !string.IsNullOrEmpty(item)).Cast<string>().ToArray();
        var comparison = policy.GetProperty("comparison").GetString() switch
        {
            "ordinalIgnoreCase" => StringComparison.OrdinalIgnoreCase,
            "ordinal" => StringComparison.Ordinal,
            var value => throw new InvalidOperationException($"Unsupported handoff key comparison '{value}'."),
        };
        var selected = context
            .Where(pair => fragments.Any(fragment => pair.Key.Contains(fragment, comparison)))
            .ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.Ordinal);

        return selected.Count > 0 ? selected : new Dictionary<string, object?>(StringComparer.Ordinal);
    }

    private static IReadOnlyList<string> BuildMustShowToUserFiles(WorkflowAuditArtifacts? auditArtifacts)
    {
        if (auditArtifacts is null)
        {
            return Array.Empty<string>();
        }

        var delivery = auditArtifacts.MermaidDelivery;
        var files = new List<string?>
        {
            delivery?.WorkspaceMermaidFile ?? auditArtifacts.MermaidFile,
            delivery?.WorkspaceHtmlFile ?? auditArtifacts.HtmlFile,
            delivery?.WorkspaceAnalysisFile ?? auditArtifacts.AnalysisFile,
            delivery?.WorkspaceDataflowFile ?? auditArtifacts.DataflowFile,
            auditArtifacts.MermaidFile,
            auditArtifacts.HtmlFile,
            auditArtifacts.WorkflowBackupFile,
        };

        if (!string.IsNullOrWhiteSpace(auditArtifacts.SummaryFile))
        {
            files.Add(auditArtifacts.SummaryFile);
        }
        if (!string.IsNullOrWhiteSpace(auditArtifacts.AnalysisFile))
        {
            files.Add(auditArtifacts.AnalysisFile);
        }
        if (!string.IsNullOrWhiteSpace(auditArtifacts.DataflowFile))
        {
            files.Add(auditArtifacts.DataflowFile);
        }
        if (!string.IsNullOrWhiteSpace(auditArtifacts.CompileFeedbackFile))
        {
            files.Add(auditArtifacts.CompileFeedbackFile);
        }
        if (!string.IsNullOrWhiteSpace(auditArtifacts.ReuseManifestFile))
        {
            files.Add(auditArtifacts.ReuseManifestFile);
        }

        return files
            .Where(static file => !string.IsNullOrWhiteSpace(file))
            .Select(static file => file!)
            .Where(IsReadableFile)
            .Select(LocalFileUrl.FromPath)
            .Distinct(StringComparer.Ordinal)
            .ToArray();
    }


    private static bool IsReadableFile(string path)
    {
        if (!File.Exists(path))
        {
            return false;
        }

        try
        {
            using var stream = File.OpenRead(path);
            return stream.CanRead;
        }
        catch (IOException)
        {
            return false;
        }
        catch (UnauthorizedAccessException)
        {
            return false;
        }
    }


    private static string BuildWorkflowLocationSummary(string status, string? currentNodeId, string? nextNodeId, string? currentStepKind, bool renderChanged)
    {
        var current = string.IsNullOrWhiteSpace(currentNodeId) ? "unknown node" : currentNodeId;
        var next = string.IsNullOrWhiteSpace(nextNodeId) ? null : nextNodeId;
        var step = string.IsNullOrWhiteSpace(currentStepKind) ? null : currentStepKind;
        var renderSummary = renderChanged ? "Mermaid render updated in this call." : "Mermaid render unchanged in this call.";

        if (!string.IsNullOrWhiteSpace(step) && !string.IsNullOrWhiteSpace(next))
        {
            return $"SO workflow is {status} at '{current}' with step kind '{step}', next node '{next}'. {renderSummary}";
        }

        if (!string.IsNullOrWhiteSpace(step))
        {
            return $"SO workflow is {status} at '{current}' with step kind '{step}'. {renderSummary}";
        }

        if (!string.IsNullOrWhiteSpace(next))
        {
            return $"SO workflow is {status} at '{current}', next node '{next}'. {renderSummary}";
        }

        return $"SO workflow is {status} at '{current}'. {renderSummary}";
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
            await File.WriteAllTextAsync(temporaryPath, content, new System.Text.UTF8Encoding(false)).ConfigureAwait(false);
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

    private static async Task PersistSessionAsync(string workflowFile, DefaultWorkflowTaskTrackingService service, string instanceId)
    {
        var instance = await service.GetInstanceAsync(instanceId).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Workflow instance '{instanceId}' was not found after execution.");

        await WriteTextAtomicallyAsync(workflowFile, WorkflowJsonSerializer.Serialize(instance)).ConfigureAwait(false);
        var eventsFile = GetEventsFile(workflowFile);
        var metadataFile = GetEventsMetadataFile(workflowFile);
        var serializedHistory = instance.History
            .Select(entry => JsonSerializer.Serialize(entry, JsonOptions))
            .ToArray();
        if (!File.Exists(eventsFile) || !await EventSidecarLineageMatchesAsync(metadataFile, instance.InstanceId).ConfigureAwait(false))
        {
            await RewriteEventSidecarAsync(eventsFile, metadataFile, instance.InstanceId, serializedHistory).ConfigureAwait(false);
            return;
        }

        var existingLines = await File.ReadAllLinesAsync(eventsFile).ConfigureAwait(false);
        var existingCount = existingLines.Length;
        if (existingCount > instance.History.Count || !HistoryPrefixMatches(existingLines, instance.History))
        {
            await RewriteEventSidecarAsync(eventsFile, metadataFile, instance.InstanceId, serializedHistory).ConfigureAwait(false);
            return;
        }

        var newLines = serializedHistory.Skip(existingCount).ToArray();
        if (newLines.Length > 0)
        {
            await File.AppendAllLinesAsync(eventsFile, newLines).ConfigureAwait(false);
        }
    }

    private static async Task<bool> EventSidecarLineageMatchesAsync(string metadataFile, string instanceId)
    {
        if (!File.Exists(metadataFile))
        {
            return false;
        }

        try
        {
            var metadata = JsonSerializer.Deserialize<EventSidecarMetadata>(
                await File.ReadAllTextAsync(metadataFile).ConfigureAwait(false),
                JsonOptions);
            return metadata is not null
                && string.Equals(metadata.InstanceId, instanceId, StringComparison.Ordinal);
        }
        catch (JsonException)
        {
            return false;
        }
    }

    private static async Task RewriteEventSidecarAsync(
        string eventsFile,
        string metadataFile,
        string instanceId,
        IReadOnlyList<string> serializedHistory)
    {
        var directory = Path.GetDirectoryName(eventsFile) ?? Directory.GetCurrentDirectory();
        Directory.CreateDirectory(directory);
        var suffix = $".{Guid.NewGuid():N}.tmp";
        var temporaryEventsFile = eventsFile + suffix;
        var temporaryMetadataFile = metadataFile + suffix;
        try
        {
            await File.WriteAllLinesAsync(temporaryEventsFile, serializedHistory).ConfigureAwait(false);
            await File.WriteAllTextAsync(
                temporaryMetadataFile,
                JsonSerializer.Serialize(new EventSidecarMetadata(instanceId), JsonOptions)).ConfigureAwait(false);
            File.Move(temporaryEventsFile, eventsFile, overwrite: true);
            File.Move(temporaryMetadataFile, metadataFile, overwrite: true);
        }
        finally
        {
            if (File.Exists(temporaryEventsFile))
            {
                File.Delete(temporaryEventsFile);
            }

            if (File.Exists(temporaryMetadataFile))
            {
                File.Delete(temporaryMetadataFile);
            }
        }
    }

    private static bool HistoryPrefixMatches(IReadOnlyList<string> existingLines, IReadOnlyList<WorkflowHistoryEntry> history)
    {
        if (existingLines.Count > history.Count)
        {
            return false;
        }

        for (var index = 0; index < existingLines.Count; index++)
        {
            try
            {
                var existing = JsonSerializer.Deserialize<WorkflowHistoryEntry>(existingLines[index], JsonOptions);
                var expected = history[index];
                if (existing is null
                    || existing.Timestamp != expected.Timestamp
                    || !string.Equals(existing.NodeId, expected.NodeId, StringComparison.Ordinal)
                    || existing.NodeType != expected.NodeType
                    || existing.Status != expected.Status
                    || !string.Equals(existing.Message, expected.Message, StringComparison.Ordinal)
                    || !string.Equals(
                        JsonSerializer.Serialize(existing.ContextChanges, JsonOptions),
                        JsonSerializer.Serialize(expected.ContextChanges, JsonOptions),
                        StringComparison.Ordinal))
                {
                    return false;
                }
            }
            catch (JsonException)
            {
                return false;
            }
        }

        return true;
    }
    private static async Task<Dictionary<string, object?>?> LoadContextDeltaAsync(string? contextFile)
    {
        if (string.IsNullOrWhiteSpace(contextFile))
        {
            return null;
        }

        var json = await File.ReadAllTextAsync(contextFile).ConfigureAwait(false);
        return JsonSerializer.Deserialize<Dictionary<string, object?>>(json, WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
            ?? new Dictionary<string, object?>(StringComparer.Ordinal);
    }

    private static async Task<SkillResumeEnvelope> LoadResumeEnvelopeAsync(string resultFile)
    {
        var json = await File.ReadAllTextAsync(resultFile).ConfigureAwait(false);
        return JsonSerializer.Deserialize<SkillResumeEnvelope>(json, WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
            ?? throw new InvalidOperationException("Failed to deserialize resume envelope.");
    }

    private static string CreateLsContextContractJson()
    {
        var contract = new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["name"] = "so-ls",
            ["inputs"] = new Dictionary<string, object?>(StringComparer.Ordinal),
            ["outputs"] = new Dictionary<string, object?>(StringComparer.Ordinal),
            ["default_assumptions"] = new Dictionary<string, object?>(StringComparer.Ordinal),
            ["context_fields"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["schemaVersion"] = ContextFieldCatalog.CurrentSchemaVersion,
                ["fields"] = new object?[]
                {
                    new Dictionary<string, object?>(StringComparer.Ordinal)
                    {
                        ["path"] = "listing",
                        ["type"] = "string",
                        ["nullable"] = true,
                        ["owner"] = "runtime",
                        ["description"] = "Directory listing output.",
                    },
                },
            },
        };
        return JsonSerializer.Serialize(contract, JsonOptions);
    }

    private static WorkflowInstance CreateLsWorkflow(string path, ContractBinding contractBinding)
    {


        var start = new StateNode
        {
            Id = "state.start",
            Name = "Start",
            WorkflowPhase = "01 Directory listing",
            Groups =
            [
                new TransitionGroup
                {
                    Id = "group.list",
                    TransitionIds = ["transition.list"],
                },
            ],
        };

        var end = new StateNode
        {
            Id = "state.done",
            Name = "Done",
            WorkflowPhase = "01 Directory listing",
        };

        var transition = new CommandTransition
        {
            Id = "transition.list",
            Name = "List directory",
            Description = "List directory contents through a wrapped command-line execution",
            TargetNodeId = end.Id,
            OutputPath = "listing",
            StepKind = WorkflowStepKind.ToolCall,
            Command = new CommandInvocation
            {
                Kind = CommandInvocationKind.NativeCode,
                Name = "directory.list",
                Parameters = new Dictionary<string, object?>(StringComparer.Ordinal)
                {
                    ["path"] = path,
                },
            },
        };

        return new WorkflowInstance
        {
            InstanceId = Guid.NewGuid().ToString("N"),
            ContractBinding = contractBinding,
            Status = WorkflowStatus.ReadyToStart,
            StartNodeId = start.Id,
            CurrentNodeId = start.Id,
            EndNodeId = end.Id,
            Nodes = new Dictionary<string, ITaskNode>(StringComparer.Ordinal)
            {
                [start.Id] = start,
                [end.Id] = end,
                [transition.Id] = transition,
            },
        };
    }

    private static AuditReuseRequest? CreateAuditReuseRequest(IReadOnlyList<string> args)
    {
        var sourceStep = GetOption(args, "--reuse-audit-step");
        var reason = GetOption(args, "--reuse-audit-reason");
        var verifiedBy = GetOption(args, "--reuse-audit-verified-by");
        if (sourceStep is null && reason is null && verifiedBy is null)
        {
            return null;
        }

        if (string.IsNullOrWhiteSpace(sourceStep) || string.IsNullOrWhiteSpace(reason) || string.IsNullOrWhiteSpace(verifiedBy))
        {
            throw new InvalidOperationException("--reuse-audit-step, --reuse-audit-reason, and --reuse-audit-verified-by must be supplied together.");
        }

        RuntimeArtifactPathGuard.EnsureAuditOutputOutsideSkillDirectory(sourceStep, "--reuse-audit-step");
        return new AuditReuseRequest(sourceStep, reason, verifiedBy);
    }
    private static string? GetOption(IReadOnlyList<string> args, string name)
    {
        for (var index = 0; index < args.Count - 1; index++)
        {
            if (string.Equals(args[index], name, StringComparison.Ordinal))
            {
                return args[index + 1];
            }
        }

        return null;
    }

    private static string GetRequiredOption(IReadOnlyList<string> args, string name)
    {
        return GetOption(args, name)
            ?? throw new InvalidOperationException($"Missing required option '{name}'.");
    }

    private static int GetRequiredInt32Option(IReadOnlyList<string> args, string name)
    {
        var value = GetRequiredOption(args, name);
        if (!int.TryParse(value, out var parsed))
        {
            throw new InvalidOperationException($"Option '{name}' must be a valid integer.");
        }

        return parsed;
    }

    private static int GetOptionalInt32Option(IReadOnlyList<string> args, string name, int defaultValue)
    {
        var value = GetOption(args, name);
        if (value is null)
        {
            return defaultValue;
        }

        if (!int.TryParse(value, out var parsed))
        {
            throw new InvalidOperationException($"Option '{name}' must be a valid integer.");
        }

        return parsed;
    }

    private static void EnsureOptionAbsent(IReadOnlyList<string> args, string name, string commandName)
    {
        if (!string.IsNullOrWhiteSpace(GetOption(args, name)))
        {
            throw new InvalidOperationException($"Option '{name}' is not supported for '{commandName}'.");
        }
    }

    private static string GetEventsFile(string workflowFile)
    {
        return workflowFile + ".events.jsonl";
    }

    private static string GetEventsMetadataFile(string workflowFile)
    {
        return GetEventsFile(workflowFile) + ".meta.json";
    }

    private static int MapExitCode(WorkflowStatus status, bool suspended, bool failed)
    {
        // The tick may fail before the persisted status catches up.
        if (failed)
        {
            status = WorkflowStatus.Failed;
        }
        else if (suspended && status is not (WorkflowStatus.Succeeded or WorkflowStatus.Failed))
        {
            status = WorkflowStatus.WaitingExternal;
        }
        return WorkflowOutput.For(status).SkillExit;
    }


    private static JsonSerializerOptions CreateJsonOptions()
    {
        var options = new JsonSerializerOptions(JsonSerializerDefaults.Web)
        {
            WriteIndented = false,
        };
        options.Converters.Add(new JsonStringEnumConverter(JsonNamingPolicy.CamelCase));
        return options;
    }

    private sealed class AuditReuseRequest(string sourceStepDirectory, string reason, string verifiedBy)
    {
        public string SourceStepDirectory { get; } = sourceStepDirectory;
        public string Reason { get; } = reason;
        public string VerifiedBy { get; } = verifiedBy;
        public bool Consumed { get; set; }
    }
    private sealed record EventSidecarMetadata(
        [property: JsonPropertyName("instance_id")] string InstanceId);
    private sealed class SkillCompileException : InvalidOperationException
    {
        public SkillCompileException(
            string message,
            WorkflowCompileFeedback compileFeedback,
            WorkflowAuditArtifacts? auditArtifacts,
            Exception? innerException)
            : base(message, innerException)
        {
            CompileFeedback = compileFeedback;
            AuditArtifacts = auditArtifacts;
        }

        public WorkflowCompileFeedback CompileFeedback { get; }

        public WorkflowAuditArtifacts? AuditArtifacts { get; }
    }



    private sealed record PersistedCliOperationResult(int ExitCode, string Output);

    private sealed class XmlFragmentWriter
    {
        private readonly TextWriter _writer;
        private readonly object _gate = new();
        private bool _wrappedExecOpen;

        public XmlFragmentWriter(TextWriter writer)
        {
            _writer = writer;
        }

        public void BeginWrappedExec(string commandLine)
        {
            lock (_gate)
            {
                if (_wrappedExecOpen)
                {
                    EndWrappedExecCore();
                }

                _writer.WriteLine("<wrapped_exec>");
                _writer.WriteLine($"<commandline>{EscapeXml(commandLine)}</commandline>");
                _writer.WriteLine("<exectionstream>");
                _writer.Flush();
                _wrappedExecOpen = true;
            }
        }

        public void WriteExecutionStreamLine(string stream, string line)
        {
            lock (_gate)
            {
                if (!_wrappedExecOpen)
                {
                    BeginWrappedExec("unknown");
                }

                _writer.WriteLine(EscapeXml($"[{stream}] {line}"));
                _writer.Flush();
            }
        }

        public void EndWrappedExec()
        {
            lock (_gate)
            {
                EndWrappedExecCore();
            }
        }

        public void WriteSoProperty(SoPropertyEnvelope envelope)
        {
            lock (_gate)
            {
                if (_wrappedExecOpen)
                {
                    EndWrappedExecCore();
                }

                _writer.WriteLine("<so_property>");
                _writer.WriteLine(JsonSerializer.Serialize(envelope, JsonOptions));
                _writer.WriteLine("</so_property>");
                _writer.Flush();
            }
        }

        private void EndWrappedExecCore()
        {
            if (!_wrappedExecOpen)
            {
                return;
            }

            _writer.WriteLine("</exectionstream>");
            _writer.WriteLine("</wrapped_exec>");
            _writer.Flush();
            _wrappedExecOpen = false;
        }

        private static string EscapeXml(string? value)
        {
            if (string.IsNullOrEmpty(value))
            {
                return string.Empty;
            }

            return value
                .Replace("&", "&amp;", StringComparison.Ordinal)
                .Replace("<", "&lt;", StringComparison.Ordinal)
                .Replace(">", "&gt;", StringComparison.Ordinal);
        }
    }

    private static string MapPublicStatus(WorkflowStatus workflowStatus)
        => WorkflowOutput.For(workflowStatus).Cli;
}
