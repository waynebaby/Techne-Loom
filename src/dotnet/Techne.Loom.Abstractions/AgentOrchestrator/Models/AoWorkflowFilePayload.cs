using System.Text.Json.Serialization;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.AgentOrchestrator.Models;

public sealed record AoWorkflowFilePayload(
    [property: JsonPropertyName("status")] string Status,
    [property: JsonPropertyName("workflow_file")] string WorkflowFile,
    [property: JsonPropertyName("event_log_file")] string EventLogFile,
    [property: JsonPropertyName("instance_id")] string InstanceId,
    [property: JsonPropertyName("current_node_id")] string CurrentNodeId,
    [property: JsonPropertyName("current_step_kind")] string? CurrentStepKind = null,
    [property: JsonPropertyName("transition_id")] string? TransitionId = null,
    [property: JsonPropertyName("wait_id")] string? WaitId = null,
    [property: JsonPropertyName("pending_waits")] IReadOnlyList<WorkflowPendingWait>? PendingWaits = null,
    [property: JsonPropertyName("result_file")] string? ResultFile = null,
    [property: JsonPropertyName("required_inputs")] IReadOnlyList<string>? RequiredInputs = null,
    [property: JsonPropertyName("summary")] WorkflowFragmentSummary? Summary = null,
    [property: JsonPropertyName("error")] string? Error = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    [property: JsonPropertyName("ask_user_endpoints")] IReadOnlyList<AskScopedWorkerEndpoint>? AskUserEndpoints = null,
    [property: JsonPropertyName("fanout_cancellation_signals")] IReadOnlyList<FanoutCancellationSignal>? FanoutCancellationSignals = null)
{
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    [JsonPropertyName("skill_hint")]
    public string? SkillHint { get; init; }

    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    [JsonPropertyName("context_fields")]
    public IReadOnlyList<ContextFieldWeaveOutField>? ContextFields { get; init; }

    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    [JsonPropertyName("context_field_warnings")]
    public IReadOnlyList<string>? ContextFieldWarnings { get; init; }

    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    [JsonPropertyName("diagnostic")]
    public WorkflowCliDiagnostic? Diagnostic { get; init; }
}
