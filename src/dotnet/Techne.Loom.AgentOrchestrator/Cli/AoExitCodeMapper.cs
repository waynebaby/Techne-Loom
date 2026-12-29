using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.AgentOrchestrator.Cli;

internal static class AoExitCodeMapper
{
    public static int Map(string status) => WorkflowOutput.AgentExitFor(status);
}
