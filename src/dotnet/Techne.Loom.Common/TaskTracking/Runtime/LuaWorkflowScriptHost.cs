using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

/// <summary>Executes Lua workflow script entrypoints through the shared Rust engine JSON boundary.</summary>
public sealed class LuaWorkflowScriptHost
{
    private const string CompilerIdentity = "Techne.Loom.SharedLuaScriptEngine/abi-v1";

    public Task<WorkflowScriptExecution<string>> ExecuteBuilderAsync(
        string scriptFile,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default) => ExecuteAsync(
            scriptFile,
            "Build",
            "return Build(ctx:get('script.input'))",
            catalog,
            context,
            cancellationToken);

    public Task<WorkflowScriptExecution<string>> ExecuteEditorAsync(
        string scriptFile,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default) => ExecuteAsync(
            scriptFile,
            "Edit",
            "return Edit(ctx:get('script.workflow'), ctx:get('script.input'))",
            catalog,
            context,
            cancellationToken);

    public Task<WorkflowScriptExecution<string>> ExecuteVerifierAsync(
        string scriptFile,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default) => ExecuteAsync(
            scriptFile,
            "Verify",
            "return Verify(ctx:get('script.actual'), ctx:get('script.reference'), ctx:get('script.model'))",
            catalog,
            context,
            cancellationToken);

    private static async Task<WorkflowScriptExecution<string>> ExecuteAsync(
        string scriptFile,
        string entryPoint,
        string invocation,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(catalog);
        ArgumentNullException.ThrowIfNull(context);
        var fullPath = string.IsNullOrWhiteSpace(scriptFile) ? string.Empty : Path.GetFullPath(scriptFile);
        var feedback = new WorkflowScriptExecutionFeedback
        {
            ScriptFile = fullPath,
            EntryPoint = entryPoint,
            CompilerIdentity = CompilerIdentity,
        };
        if (string.IsNullOrWhiteSpace(scriptFile))
        {
            return Failed(feedback, "LOOM.SCRIPT.INPUT.MISSING_FILE", "contract", "A Lua workflow script file is required.", "Provide an existing Lua workflow script file.");
        }

        string source;
        try
        {
            source = await File.ReadAllTextAsync(fullPath, cancellationToken).ConfigureAwait(false);
        }
        catch (FileNotFoundException exception)
        {
            return Failed(feedback, "LOOM.SCRIPT.INPUT.FILE_NOT_FOUND", "contract", exception.Message, "Provide an existing Lua workflow script file.");
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            return Failed(feedback, "LOOM.SCRIPT.INPUT.READ_FAILED", "contract", exception.Message, "Make the Lua workflow script file readable and try again.");
        }

        var executable = $"{source}{Environment.NewLine}{invocation}";
        try
        {
            LuaScriptEngineNative.Compile(executable);
            var json = LuaScriptEngineNative.EvaluateJson(executable, catalog, context, cancellationToken);
            feedback.Status = "succeeded";
            feedback.DiagnosticCode = "LOOM.SCRIPT.OK";
            feedback.DiagnosticCategory = "semantic";
            feedback.Error = null;
            feedback.SuggestedFix = null;
            return new WorkflowScriptExecution<string> { Value = json, Feedback = feedback };
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (Exception exception) when (exception is InvalidOperationException
                                           or DllNotFoundException
                                           or EntryPointNotFoundException
                                           or BadImageFormatException)
        {
            var code = exception.Message.Split(':', 2)[0];
            return Failed(
                feedback,
                code.StartsWith("LOOM.", StringComparison.Ordinal) ? code : "LOOM.LUA.ENGINE.UNAVAILABLE",
                CategoryFor(code),
                exception.Message,
                "Correct the Lua script or install the matching shared Lua Script Engine native library.");
        }
    }

    private static WorkflowScriptExecution<string> Failed(
        WorkflowScriptExecutionFeedback feedback,
        string code,
        string category,
        string message,
        string suggestedFix)
    {
        feedback.Status = "failed";
        feedback.DiagnosticCode = code;
        feedback.DiagnosticCategory = category;
        feedback.Error = message;
        feedback.SuggestedFix = suggestedFix;
        feedback.Diagnostics =
        [
            new WorkflowScriptDiagnostic
            {
                Id = code,
                Severity = "error",
                Message = message,
            },
        ];
        return new WorkflowScriptExecution<string> { Feedback = feedback };
    }

    private static string CategoryFor(string code)
        => code.Contains("COMPILE.SYNTAX", StringComparison.Ordinal) ? "syntax"
            : code.Contains("RESOURCE", StringComparison.Ordinal) || code.Contains("CANCELLED", StringComparison.Ordinal) ? "resource"
            : code.Contains("CONTRACT", StringComparison.Ordinal) || code.Contains("FIELD_UNDECLARED", StringComparison.Ordinal) ? "contract"
            : "runtime";
}
