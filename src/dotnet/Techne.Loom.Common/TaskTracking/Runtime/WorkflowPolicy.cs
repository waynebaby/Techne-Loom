using System.Text.Json;

namespace Techne.Loom.Common.TaskTracking.Runtime;

/// <summary>Read the immutable Rust rules once per process, before admitting workflow writes.</summary>
internal static class WorkflowPolicy
{
    private static readonly Lazy<JsonElement> Catalog = new(Load);

    internal static JsonElement Section(string name) => Catalog.Value.GetProperty(name);
    internal static void EnsureAvailable() => _ = Catalog.Value;

    private static JsonElement Load()
    {
#if LOOM_NATIVE_WORKFLOW_CORE
        var root = JsonSerializer.Deserialize<JsonElement>(LuaScriptEngineNative.ReadWorkflowPolicyCatalog());
#else
        using var stream = typeof(WorkflowPolicy).Assembly.GetManifestResourceStream("Loom.WorkflowPolicy.v1")
            ?? throw new InvalidOperationException("Missing standalone workflow policy catalog.");
        var root = JsonSerializer.Deserialize<JsonElement>(stream);
#endif
        if (root.ValueKind != JsonValueKind.Object || root.GetProperty("version").GetInt32() != 1)
        {
            throw new InvalidOperationException("Unsupported workflow policy catalog.");
        }
        foreach (var name in new[] { "diagnostics", "admission", "handoff", "decisions", "journal" })
        {
            if (!root.TryGetProperty(name, out var section) || section.ValueKind != JsonValueKind.Object)
            {
                throw new InvalidOperationException($"Missing workflow policy section '{name}'.");
            }
        }
        return root;
    }
}
