using System.Text.Json.Nodes;
using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.SkillOrchestrator.Tests;

public sealed class CliModelViewOutputTests
{
    [Fact]
    public void Compact_ShrinksNestedAuditArtifactsAndPreservesOtherOutput()
    {
        const string output = """{"audit_artifacts":{"workflow_id":"wf","action":"resume","sequence":7,"step_directory":"large","mermaid_file":"large"},"frames":[{"payload":{"status":"blocked","audit_artifacts":{"workflow_id":"wf","action":"progress","sequence":8,"analysis_file":"large"}}}]}""";
        var result = JsonNode.Parse(CliModelViewOutput.Compact(output))!;
        var topAudit = result["audit_artifacts"]!.AsObject();
        Assert.Equal(3, topAudit.Count);
        Assert.Equal("wf", topAudit["workflow_id"]!.GetValue<string>());
        Assert.Equal("resume", topAudit["action"]!.GetValue<string>());
        Assert.Equal(7, topAudit["sequence"]!.GetValue<int>());
        var frameAudit = result["frames"]![0]!["payload"]!["audit_artifacts"]!.AsObject();
        Assert.Equal(3, frameAudit.Count);
        Assert.Equal("progress", frameAudit["action"]!.GetValue<string>());
        Assert.Equal("blocked", result["frames"]![0]!["payload"]!["status"]!.GetValue<string>());
    }
}
