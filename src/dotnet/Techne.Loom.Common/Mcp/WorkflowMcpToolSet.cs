using System.Text.Json;
using System.Text.Json.Serialization;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.Runtime;
using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.Common.Mcp;

public static class WorkflowMcpToolSet
{
    public static McpToolRegistry Create(string toolPrefix)
        => Create(toolPrefix, static () => new AskScopedSubmissionStore());

    internal static McpToolRegistry Create(
        string toolPrefix,
        Func<AskScopedSubmissionStore> askStoreFactory)
    {
        if (string.IsNullOrWhiteSpace(toolPrefix))
        {
            throw new ArgumentException("An MCP tool prefix is required.", nameof(toolPrefix));
        }

        ArgumentNullException.ThrowIfNull(askStoreFactory);
        var registry = new McpToolRegistry();
        registry.Register(new CaptureGuideTool($"{toolPrefix}_capture_guide", toolPrefix));
        registry.Register(new InspectWorkflowFragmentTool($"{toolPrefix}_inspect_workflow_fragment"));
        registry.Register(new InspectWorkflowEventsTool($"{toolPrefix}_inspect_workflow_events"));
        registry.Register(new ListWorkflowArtifactsTool($"{toolPrefix}_list_workflow_artifacts"));
        registry.Register(new RunWorkflowTool($"{toolPrefix}_run_workflow"));
        registry.Register(new ResumeWorkflowTool($"{toolPrefix}_resume_workflow", askStoreFactory));
        registry.Register(new GetWorkflowStatusTool($"{toolPrefix}_get_workflow_status"));
        return registry;
    }

    private abstract class WorkflowToolBase : IMcpTool
    {
        protected static readonly JsonSerializerOptions OutputOptions = WorkflowJsonSerializer.CreateDefaultOptions(indented: false);

        protected WorkflowToolBase(string name, string description, string inputSchema)
        {
            Definition = new McpToolDefinition(name, description, ParseSchema(inputSchema));
        }

        public McpToolDefinition Definition { get; }

        protected WorkflowFileExecutionService ExecutionService() => new()
        {
            ExpectedRuntimeBinding = Definition.Name.Split('_', 2)[0] switch
            {
                "ao" => "dotnet-ao",
                "so" => "dotnet-so",
                _ => null
            }
        };

        public abstract Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default);

        protected static string RequiredPath(JsonElement arguments, string name)
        {
            var value = OptionalString(arguments, name);
            if (string.IsNullOrWhiteSpace(value))
            {
                throw new McpToolInputException($"The '{name}' file path is required.");
            }

            ValidatePathOnly(value, name);
            return value;
        }

        protected static string? OptionalString(JsonElement arguments, string name)
        {
            if (arguments.ValueKind != JsonValueKind.Object || !arguments.TryGetProperty(name, out var value))
            {
                return null;
            }

            if (value.ValueKind != JsonValueKind.String)
            {
                throw new McpToolInputException($"The '{name}' argument must be a string.");
            }

            return value.GetString();
        }

        protected static int? OptionalInt(JsonElement arguments, string name)
        {
            if (arguments.ValueKind != JsonValueKind.Object || !arguments.TryGetProperty(name, out var value))
            {
                return null;
            }

            if (value.ValueKind != JsonValueKind.Number || !value.TryGetInt32(out var number))
            {
                throw new McpToolInputException($"The '{name}' argument must be a 32-bit integer.");
            }

            return number;
        }

        protected static void ValidatePathOnly(string value, string name)
        {
            var trimmed = value.TrimStart();
            if (trimmed.StartsWith("{", StringComparison.Ordinal) || trimmed.StartsWith("[", StringComparison.Ordinal))
            {
                throw new McpToolInputException($"The '{name}' argument accepts a file path only; inline JSON is not supported.");
            }
        }

        protected static async Task<Dictionary<string, object?>?> LoadContextAsync(
            JsonElement arguments,
            CancellationToken ct)
        {
            var contextFile = OptionalString(arguments, "context_file");
            if (string.IsNullOrWhiteSpace(contextFile))
            {
                return null;
            }

            ValidatePathOnly(contextFile, "context_file");
            var normalizedPath = Path.GetFullPath(contextFile);
            if (!File.Exists(normalizedPath))
            {
                throw new McpToolInputException("The requested input file was not found.");
            }

            var json = await File.ReadAllTextAsync(normalizedPath, ct).ConfigureAwait(false);
            return JsonSerializer.Deserialize<Dictionary<string, object?>>(json, OutputOptions)
                ?? new Dictionary<string, object?>(StringComparer.Ordinal);
        }

        protected static async Task<McpWorkflowResumeEnvelope> LoadResumeEnvelopeAsync(
            JsonElement arguments,
            CancellationToken ct)
        {
            var resultFile = RequiredPath(arguments, "result_file");
            ValidatePathOnly(resultFile, "result_file");
            var normalizedPath = Path.GetFullPath(resultFile);
            if (!File.Exists(normalizedPath))
            {
                throw new McpToolInputException("The requested input file was not found.");
            }

            var json = await File.ReadAllTextAsync(normalizedPath, ct).ConfigureAwait(false);
            McpWorkflowResumeEnvelope envelope;
            try
            {
                envelope = JsonSerializer.Deserialize<McpWorkflowResumeEnvelope>(json, OutputOptions)
                    ?? throw new McpToolInputException("The resume result envelope is empty.");
            }
            catch (JsonException)
            {
                throw new McpToolInputException("The resume result envelope is not valid JSON.");
            }

            if (string.IsNullOrWhiteSpace(envelope.TransitionId))
            {
                throw new McpToolInputException("The resume result envelope requires a non-empty transition_id.");
            }

            return envelope;
        }

        protected static McpToolResult ExecutionResult(WorkflowFileExecutionResult result, string operationId)
        {
            var status = result.Status.Status switch
            {
                WorkflowStatus.Succeeded => "completed",
                WorkflowStatus.Failed => "failed",
                WorkflowStatus.WaitingExternal => "blocked",
                _ => "running",
            };
            var payload = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["operation_id"] = operationId,
                ["status"] = status,
                ["workflow_file"] = result.WorkflowFile,
                ["event_log_file"] = result.EventLogFile,
                ["instance_id"] = result.Status.InstanceId,
                ["current_node_id"] = result.Status.CurrentNodeId,
                ["pending_step_kind"] = result.PendingStepKind?.ToString(),
                ["pending_transition_id"] = result.PendingTransitionId,
                ["result_file"] = result.ResultFile,
                ["required_inputs"] = result.RequiredInputs,
                ["next_node_id"] = result.Outcome.NextNodeId,
                ["error_message"] = result.Outcome.ErrorMessage,
                ["ask_user_endpoints"] = result.AskUserEndpoints,
            };
            if (result.SkillHint is not null)
            {
                payload["skill_hint"] = result.SkillHint;
            }

            return McpToolResults.Json(payload, OutputOptions);
        }

        private static JsonElement ParseSchema(string schema)
        {
            using var document = JsonDocument.Parse(schema);
            return document.RootElement.Clone();
        }
    }

    private sealed class CaptureGuideTool : WorkflowToolBase
    {
        private readonly string _toolPrefix;

        public CaptureGuideTool(string name, string toolPrefix)
            : base(
                name,
                "Capture the current self-contained apphost's fresh, version-matched guide surface.",
                "{\"type\":\"object\",\"properties\":{\"operation_id\":{\"type\":\"string\"}},\"required\":[\"operation_id\"],\"additionalProperties\":false}")
        {
            _toolPrefix = toolPrefix;
        }

        public override async Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var expectedProduct = _toolPrefix switch
            {
                "ao" => LoomRuntimeProduct.AgentOrchestrator,
                "so" => LoomRuntimeProduct.SkillOrchestrator,
                _ => throw new McpToolInputException($"Unsupported workflow MCP product prefix '{_toolPrefix}'."),
            };
            var entryAssembly = System.Reflection.Assembly.GetEntryAssembly()
                ?? throw new McpToolInputException("The current apphost assembly could not be identified.");
            var identity = LoomRuntimeIdentity.FromCurrentProcess(expectedProduct, entryAssembly);
            var guide = await LoomRuntimeGuideRunner.RunAsync(
                identity,
                TimeSpan.FromSeconds(30),
                ct).ConfigureAwait(false);
            if (!string.Equals(LoomRuntimeCatalog.NormalizeVersion(guide.Version), identity.Version, StringComparison.Ordinal))
            {
                throw new McpToolInputException("The fresh guide version does not match the current apphost version.");
            }

            return McpToolResults.Json(new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["operation_id"] = operationId,
                ["status"] = "completed",
                ["runtime_version"] = guide.Version,
                ["runtime_package_id"] = identity.PackageId,
                ["runtime_rid"] = identity.RuntimeIdentifier,
                ["docs_root"] = guide.DocsRoot,
                ["guide_path"] = guide.GuidePath,
                ["guide_hash"] = guide.GuideHash,
            }, OutputOptions);
        }
    }

    private sealed class InspectWorkflowFragmentTool : WorkflowToolBase
    {
        public InspectWorkflowFragmentTool(string name)
            : base(
                name,
                "Return a bounded workflow summary or JSON Pointer fragment. Full workflow values are never returned by default.",
                """
                {
                  "type": "object",
                  "properties": {
                    "operation_id": { "type": "string", "description": "Unique id for this MCP operation." },
                    "workflow_file": { "type": "string", "description": "Existing workflow instance file path." },
                    "json_pointer": { "type": "string", "description": "Optional RFC 6901 JSON Pointer." },
                    "max_bytes": { "type": "integer", "minimum": 128 },
                    "max_array_items": { "type": "integer", "minimum": 1 },
                    "max_object_properties": { "type": "integer", "minimum": 1 },
                    "max_depth": { "type": "integer", "minimum": 1 }
                  },
                  "required": ["operation_id", "workflow_file"],
                  "additionalProperties": false
                }
                """)
        {
        }

        public override async Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var workflowFile = RequiredPath(arguments, "workflow_file");
            var defaults = WorkflowFragmentLimits.Default;
            var limits = new WorkflowFragmentLimits(
                OptionalInt(arguments, "max_bytes") ?? defaults.MaxBytes,
                OptionalInt(arguments, "max_array_items") ?? defaults.MaxArrayItems,
                OptionalInt(arguments, "max_depth") ?? defaults.MaxDepth)
            {
                MaxObjectProperties = OptionalInt(arguments, "max_object_properties") ?? defaults.MaxObjectProperties,
            };
            var result = await WorkflowFragmentReader.ReadAsync(
                workflowFile,
                OptionalString(arguments, "json_pointer"),
                limits,
                ct).ConfigureAwait(false);
            return McpToolResults.Json(result with { OperationId = operationId }, OutputOptions);
        }
    }

    private sealed class InspectWorkflowEventsTool : WorkflowToolBase
    {
        public InspectWorkflowEventsTool(string name)
            : base(
                name,
                "Return a bounded tail of the workflow event sidecar without returning the full event log.",
                """
                {
                  "type": "object",
                  "properties": {
                    "operation_id": { "type": "string", "description": "Unique id for this MCP operation." },
                    "workflow_file": { "type": "string", "description": "Existing workflow instance file path." },
                    "max_events": { "type": "integer", "minimum": 1 },
                    "max_bytes": { "type": "integer", "minimum": 128 }
                  },
                  "required": ["operation_id", "workflow_file"],
                  "additionalProperties": false
                }
                """)
        {
        }

        public override async Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var workflowFile = RequiredPath(arguments, "workflow_file");
            var defaults = new WorkflowEventFragmentLimits();
            var limits = new WorkflowEventFragmentLimits(
                OptionalInt(arguments, "max_bytes") ?? defaults.MaxBytes,
                OptionalInt(arguments, "max_events") ?? defaults.MaxEvents);
            var result = await WorkflowEventFragmentReader.ReadAsync(workflowFile, limits, ct).ConfigureAwait(false);
            return McpToolResults.Json(result with { OperationId = operationId }, OutputOptions);
        }
    }

    private sealed class ListWorkflowArtifactsTool : WorkflowToolBase
    {
        public ListWorkflowArtifactsTool(string name)
            : base(
                name,
                "Return the canonical workflow and known event-sidecar artifact manifest without reading full workflow values.",
                """
                {
                  "type": "object",
                  "properties": {
                    "operation_id": { "type": "string", "description": "Unique id for this MCP operation." },
                    "workflow_file": { "type": "string", "description": "Existing workflow instance file path." }
                  },
                  "required": ["operation_id", "workflow_file"],
                  "additionalProperties": false
                }
                """)
        {
        }

        public override Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            ct.ThrowIfCancellationRequested();
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var workflowFile = RequiredPath(arguments, "workflow_file");
            return Task.FromResult(McpToolResults.Json(WorkflowArtifactManifestReader.Read(workflowFile) with { OperationId = operationId }, OutputOptions));
        }
    }
    private sealed class RunWorkflowTool : WorkflowToolBase
    {
        public RunWorkflowTool(string name)
            : base(
                name,
                "Run a disk-backed workflow until it completes or reaches a required external result boundary.",
                """
                {
                  "type": "object",
                  "properties": {
                    "operation_id": { "type": "string", "description": "Unique id for this MCP operation." },
                    "workflow_file": { "type": "string", "description": "Existing workflow instance file path." },
                    "context_file": { "type": "string", "description": "Optional existing JSON context file path." }
                  },
                  "required": ["operation_id", "workflow_file"],
                  "additionalProperties": false
                }
                """)
        {
        }

        public override async Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var workflowFile = RequiredPath(arguments, "workflow_file");
            var context = await LoadContextAsync(arguments, ct).ConfigureAwait(false);
            var result = await ExecutionService().RunAsync(workflowFile, context, ct, operationId).ConfigureAwait(false);
            return ExecutionResult(result, operationId);
        }
    }

    private sealed class ResumeWorkflowTool : WorkflowToolBase
    {
        private readonly Func<AskScopedSubmissionStore> _askStoreFactory;
        public ResumeWorkflowTool(string name, Func<AskScopedSubmissionStore> askStoreFactory)
            : base(
                name,
                "Resume a workflow from exactly one external result, stored AskUser receipt, or offline AskUser submission. The MCP operation_id identifies this call; receipt-based resumes use their persisted workflow operation id.",
                """
                {
                  "type": "object",
                  "properties": {
                    "operation_id": { "type": "string", "description": "Unique id for this MCP invocation; result-file resumes also use it for workflow replay." },
                    "workflow_file": { "type": "string", "description": "Existing workflow instance file path." },
                    "result_file": { "type": "string", "description": "Existing structured result envelope file path." },
                    "ask_id": { "type": "string", "description": "ID of a submitted AskUser receipt in the local ask store." },
                    "wait_for_ask": { "type": "boolean", "description": "Wait for this ask_id to be submitted before resuming; does not hold the workflow file lock while waiting." },
                    "wait_timeout_seconds": { "type": "integer", "minimum": 0, "description": "Initial wait duration before periodic receipt checks; requires wait_for_ask." },
                    "offline_submission_file": { "type": "string", "description": "Existing versioned offline AskUser submission JSON file path." }
                  },
                  "required": ["operation_id", "workflow_file"],
                  "oneOf": [
                    { "required": ["result_file"] },
                    { "required": ["ask_id"] },
                    { "required": ["offline_submission_file"] }
                  ],
                  "additionalProperties": false
                }
                """)
        {
            _askStoreFactory = askStoreFactory ?? throw new ArgumentNullException(nameof(askStoreFactory));
        }

        public override async Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var workflowFile = RequiredPath(arguments, "workflow_file");
            var resultFile = OptionalString(arguments, "result_file");
            var askId = OptionalString(arguments, "ask_id");
            var offlineSubmissionFile = OptionalString(arguments, "offline_submission_file");
            var waitForAsk = false;
            if (arguments.TryGetProperty("wait_for_ask", out var waitForAskValue))
            {
                if (waitForAskValue.ValueKind is not (JsonValueKind.True or JsonValueKind.False))
                {
                    throw new McpToolInputException("The 'wait_for_ask' argument must be a boolean.");
                }

                waitForAsk = waitForAskValue.GetBoolean();
            }

            var waitTimeoutSpecified = arguments.TryGetProperty("wait_timeout_seconds", out _);
            var waitOptions = AskScopedWaitOptions.FromInitialWaitSeconds(
                OptionalInt(arguments, "wait_timeout_seconds") ?? AskScopedWaitOptions.DefaultInitialWaitTimeoutSeconds);
            var sourceCount = new[]
            {
                arguments.TryGetProperty("result_file", out _),
                arguments.TryGetProperty("ask_id", out _),
                arguments.TryGetProperty("offline_submission_file", out _),
            }.Count(static isSpecified => isSpecified);
            if (sourceCount != 1)
            {
                throw new McpToolInputException("Provide exactly one of result_file, ask_id, or offline_submission_file.");
            }

            if (waitForAsk && string.IsNullOrWhiteSpace(askId))
            {
                throw new McpToolInputException("wait_for_ask requires ask_id.");
            }

            if (waitTimeoutSpecified && !waitForAsk)
            {
                throw new McpToolInputException("wait_timeout_seconds requires wait_for_ask.");
            }

            WorkflowFileExecutionResult result;
            var service = ExecutionService();
            if (!string.IsNullOrWhiteSpace(resultFile))
            {
                var envelope = await LoadResumeEnvelopeAsync(arguments, ct).ConfigureAwait(false);
                result = await service.ResumeAsync(
                    workflowFile,
                    envelope.TransitionId,
                    envelope.CorrelationKey,
                    envelope.Payload,
                    envelope.ResultId,
                    ct,
                    operationId).ConfigureAwait(false);
            }
            else if (!string.IsNullOrWhiteSpace(askId))
            {
                var store = _askStoreFactory();
                result = waitForAsk
                    ? await service.WaitForAskUserReceiptAndResumeAsync(workflowFile, askId, store, waitOptions, ct).ConfigureAwait(false)
                    : await service.ResumeFromAskUserReceiptAsync(workflowFile, askId, store, ct).ConfigureAwait(false);
            }
            else
            {
                var submissionPath = McpToolArguments.RequiredExistingPath(arguments, "offline_submission_file");
                var submissionJson = await File.ReadAllTextAsync(submissionPath, ct).ConfigureAwait(false);
                AskScopedOfflineSubmission submission;
                try
                {
                    submission = JsonSerializer.Deserialize<AskScopedOfflineSubmission>(submissionJson, OutputOptions)
                        ?? throw new McpToolInputException("The offline AskUser submission is empty.");
                }
                catch (JsonException)
                {
                    throw new McpToolInputException("The offline AskUser submission must be valid versioned JSON.");
                }

                var store = _askStoreFactory();
                result = await service.ResumeFromAskUserOfflineSubmissionAsync(workflowFile, submission, store, ct).ConfigureAwait(false);
            }

            return ExecutionResult(result, operationId);
        }
    }

    private sealed class GetWorkflowStatusTool : WorkflowToolBase
    {
        public GetWorkflowStatusTool(string name)
            : base(
                name,
                "Return the current status projection for a disk-backed workflow without reading or returning its full contents.",
                """
                {
                  "type": "object",
                  "properties": {
                    "operation_id": { "type": "string", "description": "Unique id for this MCP operation." },
                    "workflow_file": { "type": "string", "description": "Existing workflow instance file path." }
                  },
                  "required": ["operation_id", "workflow_file"],
                  "additionalProperties": false
                }
                """)
        {
        }

        public override async Task<McpToolResult> InvokeAsync(JsonElement arguments, CancellationToken ct = default)
        {
            var operationId = McpToolArguments.RequiredOperationId(arguments, "operation_id");
            var workflowFile = RequiredPath(arguments, "workflow_file");
            var result = await new WorkflowFileExecutionService().GetStatusAsync(workflowFile, ct).ConfigureAwait(false);
            return ExecutionResult(result, operationId);
        }
    }

}
