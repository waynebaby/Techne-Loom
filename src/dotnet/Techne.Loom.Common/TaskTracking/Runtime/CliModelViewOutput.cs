using System.Text.Json.Nodes;

namespace Techne.Loom.Common.TaskTracking.Runtime;

public static class CliModelViewOutput
{
    public static string Compact(string output)
    {
        var lines = output.Split(Environment.NewLine, StringSplitOptions.None);
        for (var index = 0; index < lines.Length; index++)
        {
            var trimmed = lines[index].Trim();
            if (!trimmed.StartsWith("{", StringComparison.Ordinal))
            {
                continue;
            }

            try
            {
                var node = JsonNode.Parse(trimmed);
                CompactNode(node);
                lines[index] = node?.ToJsonString() ?? trimmed;
            }
            catch (System.Text.Json.JsonException)
            {
            }
        }

        return string.Join(Environment.NewLine, lines);
    }

    private static void CompactNode(JsonNode? node)
    {
        if (node is JsonObject obj)
        {
            if (obj["audit_artifacts"] is JsonObject artifacts)
            {
                var compact = new JsonObject();
                foreach (var key in new[] { "workflow_id", "action", "sequence" })
                {
                    if (artifacts[key] is { } value)
                    {
                        compact[key] = value.DeepClone();
                    }
                    else if (artifacts.ContainsKey(key))
                    {
                        compact[key] = null;
                    }
                }
                obj["audit_artifacts"] = compact;
            }

            if (obj["payload"] is JsonObject payload) CompactNode(payload);
            if (obj["frames"] is JsonArray frames)
            {
                foreach (var frame in frames) CompactNode(frame);
            }
        }
    }
}
