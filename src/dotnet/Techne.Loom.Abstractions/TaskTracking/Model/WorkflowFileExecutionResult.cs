using System.Text;
using System.Text.Json.Serialization;
using Techne.Loom.Abstractions.TaskTracking;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Abstractions.TaskTracking.Runtime;

namespace Techne.Loom.Common.TaskTracking.Runtime;

public sealed record WorkflowFileExecutionResult(
    string WorkflowFile,
    string EventLogFile,
    WorkflowInstanceStatus Status,
    EngineTickOutcome Outcome,
    string? PendingTransitionId,
    WorkflowStepKind? PendingStepKind,
    string? ResultFile,
    IReadOnlyList<string> RequiredInputs)
{
    [JsonPropertyName("transition_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TransitionId => PendingTransitionId;

    [JsonPropertyName("wait_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? WaitId => PendingWaits.FirstOrDefault()?.WaitId;

    [JsonPropertyName("pending_waits")]
    public IReadOnlyList<WorkflowPendingWait> PendingWaits { get; init; } = [];

    [JsonIgnore]
    public IReadOnlyList<AskScopedWorkerEndpoint> AskUserEndpoints { get; init; } = [];

    [JsonPropertyName("skill_hint")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SkillHint { get; init; }

    [JsonPropertyName("context_fields")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<ContextFieldWeaveOutField>? ContextFields { get; init; }

    [JsonPropertyName("context_field_warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<string>? ContextFieldWarnings { get; init; }
}

public sealed record WorkflowPendingWait(
    [property: JsonPropertyName("transition_id")] string TransitionId,
    [property: JsonPropertyName("wait_id")] string WaitId)
{
    public static IReadOnlyList<WorkflowPendingWait> From(WorkflowInstance instance)
        => instance.ActiveWaitGroups
            .Where(static group => !group.Completed && !group.TimedOut)
            .SelectMany(group => group.Entries
                .Where(static entry => !entry.Completed)
                .Select(entry => new WorkflowPendingWait(group.TransitionId, entry.WaitId)))
            .ToArray();
}
