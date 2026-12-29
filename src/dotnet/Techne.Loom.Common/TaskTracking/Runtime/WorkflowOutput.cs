using System.Text.Json;
using System.Text.Json.Serialization;
using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

/// <summary>Read the Rust core's finite projection once, before the first workflow write.</summary>
internal sealed record WorkflowOutput(
    string Cli, string Mcp, string AgentFrame, int AgentExit, int SkillExit)
{
    private static readonly Lazy<IReadOnlyDictionary<WorkflowStatus, WorkflowOutput>> Catalog = new(Load);

    internal static void EnsureAvailable()
    {
        _ = Catalog.Value;
        WorkflowPolicy.EnsureAvailable();
    }

    internal static WorkflowOutput For(WorkflowStatus status) => Catalog.Value[status];

    // Compatibility sessions supply a public string instead of a WorkflowStatus.
    internal static int AgentExitFor(string status)
        => Catalog.Value.Values.FirstOrDefault(row => row.Cli == status)?.AgentExit
            ?? For(WorkflowStatus.WaitingExternal).AgentExit;

    private static IReadOnlyDictionary<WorkflowStatus, WorkflowOutput> Load()
    {
#if LOOM_NATIVE_WORKFLOW_CORE
        // Dual hosts must fail on an absent/mismatched core. Never silently downgrade.
        var bytes = LuaScriptEngineNative.ReadWorkflowOutputCatalog();
#else
        // Standalone .NET builds have no native dependency. Cargo verifies this
        // generated snapshot against the same Rust function used by the C ABI.
        using var stream = typeof(WorkflowOutput).Assembly.GetManifestResourceStream("Loom.WorkflowOutput.v1")
            ?? throw new InvalidOperationException("Missing standalone workflow projection catalog.");
        using var buffer = new MemoryStream();
        stream.CopyTo(buffer);
        var bytes = buffer.ToArray();
#endif
        var options = new JsonSerializerOptions
        {
            PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
            RespectRequiredConstructorParameters = true,
            RespectNullableAnnotations = true,
            UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        };
        var rows = JsonSerializer.Deserialize<Dictionary<string, WorkflowOutput>>(bytes, options)
            ?? throw new InvalidOperationException("Missing Rust workflow projection rows.");
        var result = new Dictionary<WorkflowStatus, WorkflowOutput>();
        foreach (var state in Enum.GetValues<WorkflowStatus>())
        {
            var key = JsonNamingPolicy.CamelCase.ConvertName(state.ToString());
            if (!rows.TryGetValue(key, out var row) || row is null
                || string.IsNullOrWhiteSpace(row.Cli) || string.IsNullOrWhiteSpace(row.Mcp)
                || string.IsNullOrWhiteSpace(row.AgentFrame)
                || row.AgentExit is < 0 or > 255 || row.SkillExit is < 0 or > 255)
            {
                throw new InvalidOperationException($"Invalid Rust workflow projection for '{key}'.");
            }
            result.Add(state, row);
        }
        if (rows.Count != result.Count)
        {
            throw new InvalidOperationException("Workflow projection catalog does not match WorkflowStatus.");
        }
        return result;
    }
}
