using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

public sealed class LuaExpressionCompiler
{
    public const string Language = ExpressionContract.LuaLanguage;
    public const string LanguageVersion = ExpressionContract.LuaLanguageVersion;
    public const string ContractId = ExpressionContract.LuaContractId;
    public const string ContractVersion = ExpressionContract.LuaContractVersion;

    private static readonly HashSet<string> SupportedCapabilities = new(StringComparer.Ordinal)
    {
        ExpressionCapabilityIds.ContextGet,
        ExpressionCapabilityIds.ContextHas,
    };

    public ExpressionCompileResult Compile(
        ExpressionBinding binding,
        ExpressionDefinition definition,
        string field = "expression") => Failed(
            binding,
            definition,
            field,
            "LOOM.LUA.CONTEXT.CATALOG_REQUIRED",
            "A verified context_fields catalog is required to compile a Lua predicate.",
            "Provide the root context_fields catalog and compile again.");

    public ExpressionCompileResult CompileWithContextFieldCatalog(
        ExpressionBinding binding,
        ExpressionDefinition definition,
        ContextFieldCatalog catalog,
        string field = "expression")
    {
        ArgumentNullException.ThrowIfNull(binding);
        ArgumentNullException.ThrowIfNull(definition);
        ArgumentNullException.ThrowIfNull(catalog);
        var feedback = CreateFeedback(binding, definition, field);
        if (!string.Equals(binding.Language, Language, StringComparison.Ordinal)
            || !string.Equals(binding.LanguageVersion, LanguageVersion, StringComparison.Ordinal)
            || !string.Equals(binding.ContractId, ContractId, StringComparison.Ordinal)
            || !string.Equals(binding.ContractVersion, ContractVersion, StringComparison.Ordinal)
            || !string.Equals(binding.CompileFeedbackContract, ExpressionContract.DetailedCompileFeedbackContract, StringComparison.Ordinal))
        {
            return Failed(feedback, "LOOM.LUA.CONTRACT.UNSUPPORTED_BINDING",
                "The Lua binding must select lua 5.4, loom.expression.lua v1, and detailedCompileFeedbackV1.",
                "Correct the root expressionBinding fields and recompile.");
        }

        if (!string.Equals(definition.Kind, "predicate", StringComparison.Ordinal)
            || !string.Equals(definition.ResultType, "bool", StringComparison.Ordinal))
        {
            return Failed(feedback, "LOOM.LUA.CONTRACT.UNSUPPORTED_KIND",
                "The shared Lua engine currently accepts boolean predicate expressions.",
                "Use kind predicate and resultType bool.");
        }

        var unknownCapability = binding.RequiredExpressionCapabilities
            .FirstOrDefault(capability => !SupportedCapabilities.Contains(capability));
        if (unknownCapability is not null)
        {
            return Failed(feedback, "LOOM.LUA.CAPABILITY.UNKNOWN",
                $"Lua capability '{unknownCapability}' is not supported by this engine adapter.",
                "Remove the capability or use an explicitly supported Lua host capability.");
        }

        try
        {
            LuaScriptEngineNative.Compile(definition.Source);
        }
        catch (Exception exception) when (exception is InvalidOperationException
                                           or DllNotFoundException
                                           or EntryPointNotFoundException
                                           or BadImageFormatException)
        {
            var code = exception.Message.Split(':', 2)[0];
            var result = Failed(feedback, code.StartsWith("LOOM.", StringComparison.Ordinal)
                    ? code
                    : "LOOM.LUA.ENGINE.UNAVAILABLE",
                exception.Message,
                "Install the matching shared Lua Script Engine native library and retry.");
            var span = TryGetSourceLineSpan(definition.Source, exception.Message);
            result.Feedback.SourceSpan = span;
            if (result.Feedback.Diagnostics.Count > 0)
            {
                result.Feedback.Diagnostics[0].SourceSpan = span;
            }
            return result;
        }

        feedback.Status = "succeeded";
        feedback.DiagnosticCode = "LOOM.EXPR.OK";
        feedback.DiagnosticCategory = "semantic";
        feedback.Severity = "info";
        feedback.Message = "Lua 5.4 predicate source compiled successfully.";
        feedback.Kind = definition.Kind;
        feedback.ResultType = definition.ResultType;
        feedback.Capabilities = [.. binding.RequiredExpressionCapabilities];
        feedback.DiagnosticCount = 0;
        feedback.Diagnostics = [];
        return ExpressionCompileResult.Succeeded(feedback, context =>
            LuaScriptEngineNative.EvaluatePredicate(definition.Source, catalog, context));
    }

    private static ExpressionCompileResult Failed(
        ExpressionBinding binding,
        ExpressionDefinition definition,
        string field,
        string code,
        string message,
        string suggestedFix) => Failed(CreateFeedback(binding, definition, field), code, message, suggestedFix);

    private static ExpressionCompileResult Failed(
        ExpressionCompileFeedback feedback,
        string code,
        string message,
        string suggestedFix)
    {
        feedback.Status = "failed";
        feedback.DiagnosticCode = code;
        feedback.DiagnosticCategory = code.Contains("CAPABILITY", StringComparison.Ordinal)
            ? "capability"
            : code.Contains("ENGINE", StringComparison.Ordinal)
                ? "runtime"
                : code.Contains("SYNTAX", StringComparison.Ordinal)
                    ? "syntax"
                    : code.Contains("RESOURCE", StringComparison.Ordinal)
                        ? "security"
                        : "contract";
        feedback.Severity = "error";
        feedback.Message = message;
        feedback.SuggestedFix = suggestedFix;
        feedback.DiagnosticCount = 1;
        feedback.Diagnostics = [new ExpressionCompileDiagnostic
        {
            Code = code,
            Category = feedback.DiagnosticCategory,
            Severity = "error",
            Message = message,
            SuggestedFix = suggestedFix,
        }];
        return ExpressionCompileResult.Failed(feedback);
    }

    private static ExpressionCompileFeedback CreateFeedback(
        ExpressionBinding binding,
        ExpressionDefinition definition,
        string field) => new()
    {
        Status = "pending",
        Language = binding.Language,
        LanguageVersion = binding.LanguageVersion,
        ContractId = binding.ContractId,
        ContractVersion = binding.ContractVersion,
        Field = field,
        Kind = definition.Kind,
        EntryPoint = definition.EntryPoint,
        ResultType = definition.ResultType,
        CompilerIdentity = "Techne.Loom.SharedLuaScriptEngine/abi-v1",
    };

    private static ExpressionSourceSpan? TryGetSourceLineSpan(string source, string message)
    {
        const string sourceMarker = "[string \"loom-expression\"]:";
        var markerIndex = message.IndexOf(sourceMarker, StringComparison.Ordinal);
        if (markerIndex < 0)
        {
            return null;
        }

        var lineStart = markerIndex + sourceMarker.Length;
        var lineEnd = message.IndexOf(':', lineStart);
        if (lineEnd < 0 || !int.TryParse(message.AsSpan(lineStart, lineEnd - lineStart), out var lineNumber))
        {
            return null;
        }

        var lines = source.Replace("\r\n", "\n", StringComparison.Ordinal).Split('\n');
        if (lineNumber < 1 || lineNumber > lines.Length)
        {
            return null;
        }

        var columnEnd = lines[lineNumber - 1].EnumerateRunes().Count() + 1;
        return new ExpressionSourceSpan
        {
            StartLine = lineNumber,
            StartColumn = 1,
            EndLine = lineNumber,
            EndColumn = columnEnd,
        };
    }
}
