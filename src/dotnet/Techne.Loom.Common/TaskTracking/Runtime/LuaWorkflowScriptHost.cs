using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

/// <summary>Executes Lua workflow script entrypoints through the shared Rust engine JSON boundary.</summary>
public sealed class LuaWorkflowScriptHost
{
    private const string CompilerIdentity = "Techne.Loom.SharedLuaScriptEngine/abi-v1";

    public async Task<WorkflowScriptExecution<WorkflowInstance>> ExecuteBuilderAsync(
        string scriptFile,
        WorkflowScriptInput input,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(input);
        var result = await ExecuteStructuredAsync(
            scriptFile,
            "Build",
            "return Build(input)",
            new { input },
            cancellationToken).ConfigureAwait(false);
        return ConvertResult(result, WorkflowJsonSerializer.Deserialize);
    }

    public async Task<WorkflowScriptExecution<WorkflowInstance>> ExecuteEditorAsync(
        string scriptFile,
        WorkflowInstance workflow,
        WorkflowScriptInput input,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(workflow);
        ArgumentNullException.ThrowIfNull(input);
        var result = await ExecuteStructuredAsync(
            scriptFile,
            "Edit",
            "return Edit(workflow, input)",
            new { workflow, input },
            cancellationToken).ConfigureAwait(false);
        return ConvertResult(result, WorkflowJsonSerializer.Deserialize);
    }

    public async Task<WorkflowScriptExecution<WorkflowScriptVerificationResult>> ExecuteVerifierAsync(
        string scriptFile,
        WorkflowInstance actual,
        WorkflowInstance reference,
        WorkflowModelReference model,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(actual);
        ArgumentNullException.ThrowIfNull(reference);
        ArgumentNullException.ThrowIfNull(model);
        var result = await ExecuteStructuredAsync(
            scriptFile,
            "Verify",
            "return Verify(actual, reference, model)",
            new { actual, reference, model },
            cancellationToken).ConfigureAwait(false);
        return ConvertResult(result, json => System.Text.Json.JsonSerializer.Deserialize<WorkflowScriptVerificationResult>(
                json,
                WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
            ?? throw new InvalidOperationException("Lua Verify returned a null result."));
    }

    public async Task<WorkflowScriptExecution<WorkflowInstance>> ExecuteBuilderAsync(
        string scriptFile,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default)
    {
        var result = await ExecuteBuilderJsonAsync(scriptFile, catalog, context, cancellationToken).ConfigureAwait(false);
        return ConvertResult(result, WorkflowJsonSerializer.Deserialize);
    }

    public async Task<WorkflowScriptExecution<WorkflowInstance>> ExecuteEditorAsync(
        string scriptFile,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default)
    {
        var result = await ExecuteEditorJsonAsync(scriptFile, catalog, context, cancellationToken).ConfigureAwait(false);
        return ConvertResult(result, WorkflowJsonSerializer.Deserialize);
    }

    public async Task<WorkflowScriptExecution<WorkflowScriptVerificationResult>> ExecuteVerifierAsync(
        string scriptFile,
        ContextFieldCatalog catalog,
        ExpressionRuntimeContext context,
        CancellationToken cancellationToken = default)
    {
        var result = await ExecuteVerifierJsonAsync(scriptFile, catalog, context, cancellationToken).ConfigureAwait(false);
        return ConvertResult(result, json => System.Text.Json.JsonSerializer.Deserialize<WorkflowScriptVerificationResult>(
                json,
                WorkflowJsonSerializer.CreateDefaultOptions(indented: false))
            ?? throw new InvalidOperationException("Lua Verify returned a null result."));
    }

    public Task<WorkflowScriptExecution<string>> ExecuteBuilderJsonAsync(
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

    public Task<WorkflowScriptExecution<string>> ExecuteEditorJsonAsync(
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

    public Task<WorkflowScriptExecution<string>> ExecuteVerifierJsonAsync(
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

    private static async Task<WorkflowScriptExecution<string>> ExecuteStructuredAsync(
        string scriptFile,
        string entryPoint,
        string invocation,
        object inputs,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(inputs);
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
            var json = LuaScriptEngineNative.EvaluateAuthoringJson(executable, inputs, cancellationToken);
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

    private static WorkflowScriptExecution<T> ConvertResult<T>(
        WorkflowScriptExecution<string> source,
        Func<string, T> convert)
    {
        if (!source.IsSuccess || source.Value is null)
        {
            return new WorkflowScriptExecution<T> { Feedback = source.Feedback };
        }

        try
        {
            return new WorkflowScriptExecution<T> { Value = convert(source.Value), Feedback = source.Feedback };
        }
        catch (Exception exception) when (exception is System.Text.Json.JsonException
                                           or InvalidOperationException
                                           or NotSupportedException)
        {
            return Failed<T>(
                source.Feedback,
                "LOOM.SCRIPT.CONTRACT.INVALID_RETURN",
                "contract",
                exception.Message,
                "Return a JSON object that matches the requested workflow script result contract.");
        }
    }

    private static WorkflowScriptExecution<T> Failed<T>(
        WorkflowScriptExecutionFeedback feedback,
        string code,
        string category,
        string message,
        string suggestedFix)
    {
        Failed(feedback, code, category, message, suggestedFix);
        return new WorkflowScriptExecution<T> { Feedback = feedback };
    }

    private static string CategoryFor(string code)
        => code.Contains("COMPILE.SYNTAX", StringComparison.Ordinal) ? "syntax"
            : code.Contains("RESOURCE", StringComparison.Ordinal) || code.Contains("CANCELLED", StringComparison.Ordinal) ? "resource"
            : code.Contains("CONTRACT", StringComparison.Ordinal) || code.Contains("FIELD_UNDECLARED", StringComparison.Ordinal) ? "contract"
            : "runtime";
}
