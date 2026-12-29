using System.Text.Json;
using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

/// <summary>Carry structured facts from validation to either CLI, preserving existing exception contracts.</summary>
public static class WorkflowCliDiagnostics
{
    public static InvalidOperationException WithDiagnostic(
        this InvalidOperationException exception,
        string code,
        string field,
        string? expected = null,
        string? actual = null)
    {
        exception.Data[typeof(WorkflowCliDiagnostic)] = new WorkflowCliDiagnostic(code, field, expected, actual);
        return exception;
    }

    public static InvalidOperationException MissingInput(this InvalidOperationException exception, string field)
        => exception.WithDiagnostic("MISSING_REQUIRED_INPUT", field, "present", "missing");

    internal static InvalidOperationException RuntimeOwned(this InvalidOperationException exception, string field)
        => exception.WithDiagnostic("RUNTIME_OWNED_FIELD", field, "runtime", "external");

    internal static InvalidOperationException TypeMismatch(
        this InvalidOperationException exception, string path, string type, JsonElement value)
        => exception.WithDiagnostic("CONTEXT_TYPE_MISMATCH", path, type,
            value.ValueKind is JsonValueKind.True or JsonValueKind.False
                ? "boolean"
                : value.ValueKind.ToString().ToLowerInvariant());

    public static WorkflowCliDiagnostic FromException(Exception exception, string command)
    {
        for (Exception? current = exception; current is not null; current = current.InnerException)
        {
            if (current.Data[typeof(WorkflowCliDiagnostic)] is WorkflowCliDiagnostic diagnostic)
            {
                return diagnostic;
            }
        }

        return new WorkflowCliDiagnostic(command == "compile" ? "COMPILE_FAILED" : "COMMAND_FAILED");
    }
}
