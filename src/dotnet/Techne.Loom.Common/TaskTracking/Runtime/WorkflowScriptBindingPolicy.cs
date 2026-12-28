using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

public static class WorkflowScriptBindingPolicy
{
    public static void EnsureSupported(WorkflowScriptBinding binding, string field = "scriptBinding")
    {
        ArgumentNullException.ThrowIfNull(binding);
        if (!string.Equals(binding.ContractId, WorkflowScriptContract.ContractId, StringComparison.Ordinal)
            || !string.Equals(binding.ContractVersion, WorkflowScriptContract.ContractVersion, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"LOOM.SCRIPT.BINDING.UNSUPPORTED: {field} requires contract '{WorkflowScriptContract.ContractId}' version '{WorkflowScriptContract.ContractVersion}'.");
        }

        var supportedVersion = binding.Language switch
        {
            WorkflowScriptContract.CurrentLanguage => WorkflowScriptContract.CurrentLanguageVersion,
            WorkflowScriptContract.LuaLanguage => WorkflowScriptContract.LuaLanguageVersion,
            _ => null,
        };
        if (supportedVersion is null
            || !string.Equals(binding.LanguageVersion, supportedVersion, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"LOOM.SCRIPT.BINDING.UNSUPPORTED: {field} language '{binding.Language}' version '{binding.LanguageVersion}' is not supported.");
        }
    }

    public static bool IsLua(WorkflowScriptBinding binding)
    {
        EnsureSupported(binding);
        return string.Equals(binding.Language, WorkflowScriptContract.LuaLanguage, StringComparison.Ordinal);
    }
}
