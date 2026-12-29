using System.Text.Json.Serialization;

namespace Techne.Loom.Abstractions.TaskTracking.Model;

/// <summary>Stable machine-readable details accompanying a human-readable CLI error.</summary>
public sealed record WorkflowCliDiagnostic(
    [property: JsonPropertyName("code")] string Code,
    [property: JsonPropertyName("field")] string? Field = null,
    [property: JsonPropertyName("expected")] string? Expected = null,
    [property: JsonPropertyName("actual")] string? Actual = null);
