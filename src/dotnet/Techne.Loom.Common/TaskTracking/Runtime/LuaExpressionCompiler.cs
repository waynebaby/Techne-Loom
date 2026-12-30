using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

public sealed class LuaExpressionCompiler
{
    private const int MaxStaticAnalysisSourceCharacters = 256 * 1024;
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

        var contextCalls = ReadStaticContextCalls(definition.Source);
        var undeclaredContextCapability = contextCalls
            .Select(static call => ContextCapability(call.Method))
            .FirstOrDefault(capability => !binding.RequiredExpressionCapabilities.Contains(capability, StringComparer.Ordinal));
        if (undeclaredContextCapability is not null)
        {
            return Failed(feedback, "LOOM.LUA.CAPABILITY.REQUIRED_MISSING",
                $"The Lua source uses context capability '{undeclaredContextCapability}' but the root binding does not declare it.",
                "Add the used context capability to requiredExpressionCapabilities and recompile.");
        }

        var catalogViolation = contextCalls.FirstOrDefault(call =>
            call.Path is not null && !catalog.TryGetField(call.Path, out _));
        if (catalogViolation is not null)
        {
            var result = Failed(feedback, "LOOM.LUA.CONTEXT.FIELD_UNDECLARED",
                $"Context path '{catalogViolation.Path}' is not declared by the owning context_fields catalog.",
                "Declare this path in the root context_fields catalog or correct the Lua context path.");
            result.Feedback.SourceSpan = ToSourceSpan(definition.Source, catalogViolation.Start, catalogViolation.Length);
            result.Feedback.Diagnostics[0].SourceSpan = result.Feedback.SourceSpan;
            return result;
        }

        try
        {
            LuaScriptEngineNative.Compile(definition.Source, catalog);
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
                code == "LOOM.LUA.EXPR.TYPE_MISMATCH"
                    ? "Use return (<boolean expression>) == true or == false. Use ctx:bool for logic, ctx:text for field equality and ctx:integer for numeric ordering."
                    : "Install the matching shared Lua Script Engine native library and retry.");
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
        feedback.Capabilities = [.. contextCalls
            .Select(static call => ContextCapability(call.Method))
            .Distinct(StringComparer.Ordinal)
            .OrderBy(static capability => capability, StringComparer.Ordinal)];
        feedback.ReferencedSymbols = [.. contextCalls
            .Select(static call => call.Path is null ? $"ctx:{call.Method}" : $"ctx:{call.Method}('{call.Path}')")
            .Distinct(StringComparer.Ordinal)
            .OrderBy(static symbol => symbol, StringComparer.Ordinal)];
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
        // CLI validation surfaces the message even when structured feedback is omitted.
        if (!message.StartsWith(code + ":", StringComparison.Ordinal))
        {
            message = $"{code}: {message}";
        }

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

        var lines = LuaLines(source).ToArray();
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

    internal static string PredicateHint(ExpressionBinding binding, string csharpHint, ExpressionCompileFeedback? feedback = null)
        => binding.Language == Language
            ? feedback?.SuggestedFix ?? "Use a Lua predicate with return (<boolean expression>) == true or == false."
            : csharpHint;

    private static string ContextCapability(string method) =>
        method == "has" ? ExpressionCapabilityIds.ContextHas : ExpressionCapabilityIds.ContextGet;

    internal static List<StaticContextCall> ReadStaticContextCalls(string source)
    {
        if (source.Length > MaxStaticAnalysisSourceCharacters)
        {
            return [];
        }

        var tokens = Tokenize(source);
        var calls = new List<StaticContextCall>();
        for (var index = 0; index + 3 < tokens.Count; index++)
        {
            if (tokens[index] is not { Kind: LuaTokenKind.Identifier, Value: "ctx" }
                || index > 0 && tokens[index - 1] is { Kind: LuaTokenKind.Symbol, Value: "." or ":" }
                || tokens[index + 1] is not { Kind: LuaTokenKind.Symbol, Value: ":" }
                || tokens[index + 2] is not { Kind: LuaTokenKind.Identifier, Value: "get" or "has" or "text" or "integer" or "bool" or "nonblank" or "list" }
                || tokens[index + 3] is not { Kind: LuaTokenKind.Symbol, Value: "(" })
            {
                continue;
            }

            var method = tokens[index + 2].Value;
            if (index + 5 < tokens.Count
                && tokens[index + 4] is { Kind: LuaTokenKind.String, IsPlain: true } pathToken
                && tokens[index + 5] is { Kind: LuaTokenKind.Symbol, Value: ")" })
            {
                calls.Add(new StaticContextCall(
                    method,
                    pathToken.Value,
                    pathToken.Start,
                    pathToken.Length));
            }
            else
            {
                calls.Add(new StaticContextCall(method, null, tokens[index].Start, tokens[index + 2].Start + tokens[index + 2].Length - tokens[index].Start));
            }
        }

        return calls;
    }

    private static List<LuaToken> Tokenize(string source)
    {
        var tokens = new List<LuaToken>();
        for (var index = 0; index < source.Length;)
        {
            if (char.IsWhiteSpace(source[index]))
            {
                index++;
                continue;
            }

            if (source[index] == '-' && index + 1 < source.Length && source[index + 1] == '-')
            {
                index = SkipComment(source, index + 2);
                continue;
            }

            if (source[index] is '\'' or '"')
            {
                var token = ReadShortString(source, ref index);
                tokens.Add(token);
                continue;
            }

            if (source[index] == '[' && TryReadLongBracket(source, index, out var contentStart, out var closeStart, out var closeEnd))
            {
                tokens.Add(new LuaToken(LuaTokenKind.String, source[contentStart..closeStart], index, closeEnd - index, true));
                index = closeEnd;
                continue;
            }

            if (char.IsAsciiLetter(source[index]) || source[index] == '_')
            {
                var start = index++;
                while (index < source.Length && (char.IsAsciiLetterOrDigit(source[index]) || source[index] == '_'))
                {
                    index++;
                }
                tokens.Add(new LuaToken(LuaTokenKind.Identifier, source[start..index], start, index - start, true));
                continue;
            }

            tokens.Add(new LuaToken(LuaTokenKind.Symbol, source[index].ToString(), index, 1, true));
            index++;
        }

        return tokens;
    }

    private static LuaToken ReadShortString(string source, ref int index)
    {
        var start = index;
        var quote = source[index++];
        var valueStart = index;
        var isPlain = true;
        while (index < source.Length)
        {
            if (source[index] == '\\')
            {
                isPlain = false;
                index = Math.Min(index + 2, source.Length);
                continue;
            }
            if (source[index] == quote)
            {
                var value = source[valueStart..index];
                index++;
                return new LuaToken(LuaTokenKind.String, value, start, index - start, isPlain);
            }
            index++;
        }

        return new LuaToken(LuaTokenKind.String, source[valueStart..], start, index - start, false);
    }

    // Lua treats CR, LF, CRLF and LFCR as single line breaks. Use the
    // original offsets for diagnostics and skip one initial break in long strings.
    private static int LineBreakWidth(string source, int index)
    {
        if (index >= source.Length || source[index] is not ('\n' or '\r'))
        {
            return 0;
        }

        return index + 1 < source.Length && source[index + 1] is '\n' or '\r'
            && source[index + 1] != source[index] ? 2 : 1;
    }

    private static IEnumerable<string> LuaLines(string source)
    {
        var start = 0;
        for (var index = 0; index < source.Length; index++)
        {
            var width = LineBreakWidth(source, index);
            if (width > 0)
            {
                yield return source[start..index];
                start = index + width;
                index = start - 1;
            }
        }
        yield return source[start..];
    }

    private static int SkipComment(string source, int contentStart)
    {
        if (contentStart < source.Length
            && source[contentStart] == '['
            && TryReadLongBracket(source, contentStart, out _, out _, out var closeEnd))
        {
            return closeEnd;
        }

        var newline = source.IndexOfAny(['\n', '\r'], contentStart);
        return newline < 0 ? source.Length : newline + 1;
    }

    private static bool TryReadLongBracket(
        string source,
        int start,
        out int contentStart,
        out int closeStart,
        out int closeEnd)
    {
        contentStart = closeStart = closeEnd = start;
        if (start >= source.Length || source[start] != '[')
        {
            return false;
        }

        var cursor = start + 1;
        while (cursor < source.Length && source[cursor] == '=')
        {
            cursor++;
        }
        if (cursor >= source.Length || source[cursor] != '[')
        {
            return false;
        }

        var equalsCount = cursor - start - 1;
        contentStart = cursor + 1;
        contentStart += LineBreakWidth(source, contentStart);
        var closing = "]" + new string('=', equalsCount) + "]";
        closeStart = source.IndexOf(closing, contentStart, StringComparison.Ordinal);
        if (closeStart < 0)
        {
            closeStart = source.Length;
            closeEnd = source.Length;
            return true;
        }

        closeEnd = closeStart + closing.Length;
        return true;
    }

    private static ExpressionSourceSpan ToSourceSpan(string source, int start, int length)
    {
        var startLine = 1;
        var startColumn = 1;
        var endLine = 1;
        var endColumn = 1;
        for (var index = 0; index < source.Length && index < start + length; index++)
        {
            if (index == start)
            {
                endLine = startLine;
                endColumn = startColumn;
            }
            var width = LineBreakWidth(source, index);
            if (width > 0)
            {
                index += width - 1;
                if (index < start)
                {
                    startLine++;
                    startColumn = 1;
                }
                if (index < start + length)
                {
                    endLine++;
                    endColumn = 1;
                }
            }
            else if (!char.IsLowSurrogate(source[index]))
            {
                if (index < start)
                {
                    startColumn++;
                }
                if (index < start + length)
                {
                    endColumn++;
                }
            }
        }

        return new ExpressionSourceSpan
        {
            StartLine = startLine,
            StartColumn = startColumn,
            EndLine = endLine,
            EndColumn = endColumn,
        };
    }

    internal sealed record StaticContextCall(string Method, string? Path, int Start, int Length);

    private sealed record LuaToken(LuaTokenKind Kind, string Value, int Start, int Length, bool IsPlain);

    private enum LuaTokenKind
    {
        Identifier,
        String,
        Symbol,
    }
}
