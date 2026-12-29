using Techne.Loom.AgentOrchestrator.Models;
using Techne.Loom.AgentOrchestrator.Runtime;
using Techne.Loom.Common.TaskTracking.Runtime;
namespace Techne.Loom.AgentOrchestrator.Cli;

internal static class AoCli
{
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
            && string.Equals(tokens[1], "stdio", StringComparison.Ordinal))
        {
            try
            {
                return await AoMcpEntrypoint.RunAsync(tokens.Skip(2).ToList()).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                await Console.Error.WriteLineAsync("AO MCP stdio failed: " + ex.Message).ConfigureAwait(false);
                return 2;
            }
        }
        try
        {
            if (tokens.Count == 0)
            {
                Console.Error.WriteLine(AoCommandHandlers.UsageText);
                return 1;
            }

            if (tokens[0] == "--guide")
            {
                return await AoCommandHandlers.HandleGuideAsync(tokens.Skip(1).ToList()).ConfigureAwait(false);
            }

            if (tokens[0] == "fragment-design" && tokens.Count == 2 && tokens[1] is "--help" or "-h")
            {
                Console.WriteLine(AoCommandHandlers.FragmentDesign.Usage);
                return 0;
            }

            if (tokens.Contains("--help", StringComparer.Ordinal) || tokens.Contains("-h", StringComparer.Ordinal))
            {
                Console.WriteLine(AoCommandHandlers.UsageText);
                Console.WriteLine("Standalone workflow-independent ask: ask start --contract-file <path> | ask result --ask-id <id> | ask wait --ask-id <id> [--wait-timeout-seconds <seconds>]");
                Console.WriteLine("Phase authoring: skeleton-check --workflow-file <path> --skeleton-file <path>");
                Console.WriteLine("Fragment design: fragment-design start|status|edit|compose. Run fragment-design --help for inputs.");
                Console.WriteLine("phase-compile --workflow-file <path> --skeleton-file <path> --fragment-file <path> --phase-id <id> --output-file <path>");
                Console.WriteLine("merge --workflow-file <path> --skeleton-file <path> --result-file <path>... --output-file <path>");
                Console.WriteLine("impact --previous-workflow-file <path> --previous-skeleton-file <path> --candidate-workflow-file <path> --candidate-skeleton-file <path> --output-file <path>");
                return 0;
            }

            if (tokens[0] == "--patch")
            {
                return await AoCommandHandlers.HandlePatchAsync(tokens.Skip(1).ToList()).ConfigureAwait(false);
            }

            if (tokens[0] == "--workflow-script")
            {
                return await AoCommandHandlers.HandleWorkflowScriptAsync(tokens.Skip(1).ToList()).ConfigureAwait(false);
            }

            if (tokens[0] == "--schema-demo-output")
            {
                return await AoCommandHandlers.HandleSchemaDemoOutputAsync(tokens).ConfigureAwait(false);
            }

            if (tokens[0] is "run" or "resume" or "status")
            {
                WorkflowOutput.EnsureAvailable();
            }

            return tokens[0] switch
            {
                "ask" => await AoAskCommand.RunAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "compile" => await AoCommandHandlers.HandleCompileAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "fragment-design" => await AoCommandHandlers.FragmentDesign.RunAsync(tokens.Skip(1).ToArray()).ConfigureAwait(false),
                "skeleton-check" => await AoPhaseCommandHandlers.HandleSkeletonCheckAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "phase-compile" => await AoPhaseCommandHandlers.HandlePhaseCompileAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "merge" => await AoPhaseCommandHandlers.HandleMergeAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "impact" => await AoPhaseCommandHandlers.HandleImpactAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "prompt-plan" => await AoCommandHandlers.HandlePromptPlanAsync(tokens.Skip(1).ToList(), new AoPropertyWriter(Console.Out)).ConfigureAwait(false),
                "prompt-replan" => await AoCommandHandlers.HandlePromptReplanAsync(tokens.Skip(1).ToList(), new AoPropertyWriter(Console.Out)).ConfigureAwait(false),
                "run" => await AoCommandHandlers.HandleRunAsync(tokens.Skip(1).ToList(), new AoRuntimeService(), new AoPropertyWriter(Console.Out)).ConfigureAwait(false),
                "resume" => await AoCommandHandlers.HandleResumeAsync(tokens.Skip(1).ToList(), new AoRuntimeService(), new AoPropertyWriter(Console.Out)).ConfigureAwait(false),
                "status" => await AoCommandHandlers.HandleWorkflowFileStatusAsync(tokens.Skip(1).ToList(), new AoPropertyWriter(Console.Out)).ConfigureAwait(false),
                "inspect-workflow-fragment" => await AoCommandHandlers.HandleInspectWorkflowFragmentAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                "inspect-contract-fragment" => await AoCommandHandlers.HandleInspectContractFragmentAsync(tokens.Skip(1).ToList()).ConfigureAwait(false),
                _ => throw new InvalidOperationException($"Unknown command '{tokens[0]}'."),
            };
        }
        catch (Exception ex)
        {
            var writer = new AoPropertyWriter(Console.Out);
            writer.WriteAoProperty(new AoPropertyEnvelope(
                "error",
                DateTimeOffset.UtcNow,
                BuildTopLevelErrorPayload(ex, tokens)));
            return 2;
        }
    }

    private static AoErrorPayload BuildTopLevelErrorPayload(Exception ex, IReadOnlyList<string> tokens)
    {
        var command = tokens.FirstOrDefault() ?? "unknown";
        var commandArgs = tokens.Count > 1 ? tokens.Skip(1).ToList() : [];
        var sessionId = AoCliOptions.GetOption(commandArgs, "--session-id");
        var sessionDirectory = AoCliOptions.GetOption(commandArgs, "--session-dir");
        var workflowFile = AoCliOptions.GetOption(commandArgs, "--workflow-file");
        var workflowInstanceFile = AoCliOptions.GetOption(commandArgs, "--instance-file");
        var eventLogFile = string.Empty;
        var resultFile = AoCliOptions.GetOption(commandArgs, "--result-file") ?? string.Empty;
        var compileFailure = ex as AoCompileException;
        var auditArtifacts = compileFailure?.AuditArtifacts
            ?? (ex is WorkflowAuditDeliveryException deliveryException ? deliveryException.AuditArtifacts : null);
        var compileFeedback = compileFailure?.CompileFeedback;

        if (!string.IsNullOrWhiteSpace(sessionDirectory) && !string.IsNullOrWhiteSpace(sessionId))
        {
            var artifacts = AoSessionArtifactPaths.Resolve(sessionDirectory, sessionId);
            workflowFile ??= artifacts.WorkflowFile;
            workflowInstanceFile ??= artifacts.RuntimeWorkflowFile;
            eventLogFile = artifacts.EventLogFile;
        }

        workflowFile = NormalizePathOrEmpty(workflowFile);
        workflowInstanceFile = NormalizePathOrNull(workflowInstanceFile);
        eventLogFile = NormalizePathOrEmpty(eventLogFile);
        resultFile = NormalizePathOrEmpty(resultFile);

        return new AoErrorPayload(
            sessionId,
            workflowFile,
            workflowInstanceFile,
            eventLogFile,
            "failed",
            ex.Message,
            resultFile,
            BuildTopLevelMustShowToUserFiles(
                auditArtifacts?.MermaidDelivery?.WorkspaceMermaidFile,
                auditArtifacts?.MermaidDelivery?.WorkspaceHtmlFile,
                auditArtifacts?.MermaidDelivery?.WorkspaceAnalysisFile,
                auditArtifacts?.MermaidDelivery?.WorkspaceDataflowFile,
                auditArtifacts?.MermaidFile,
                auditArtifacts?.HtmlFile,
                auditArtifacts?.WorkflowBackupFile,
                auditArtifacts?.CompileFeedbackFile,
                auditArtifacts?.SummaryFile,
                auditArtifacts?.AnalysisFile,
                auditArtifacts?.DataflowFile,
                auditArtifacts?.ReuseManifestFile,
                workflowFile,
                workflowInstanceFile,
                eventLogFile,
                resultFile),
            BuildTopLevelWorkflowLocationSummary(command, sessionId, workflowFile, workflowInstanceFile),
            auditArtifacts,
            CompileFeedback: compileFeedback)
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


    private static string BuildTopLevelWorkflowLocationSummary(string command, string? sessionId, string workflowFile, string? workflowInstanceFile)
    {
        if (!string.IsNullOrWhiteSpace(workflowFile))
        {
            var sessionSummary = string.IsNullOrWhiteSpace(sessionId) ? string.Empty : $" for session '{sessionId}'";
            var instanceSummary = string.IsNullOrWhiteSpace(workflowInstanceFile) ? string.Empty : $", runtime workflow '{workflowInstanceFile}'";
            return $"AO CLI failed during '{command}'{sessionSummary} while working from workflow '{workflowFile}'{instanceSummary}.";
        }

        return "AO CLI failed before a workflow render context was available.";
    }

    private static string NormalizePathOrEmpty(string? path)
        => string.IsNullOrWhiteSpace(path) ? string.Empty : Path.GetFullPath(path);

    private static string? NormalizePathOrNull(string? path)
        => string.IsNullOrWhiteSpace(path) ? null : Path.GetFullPath(path);
}
