using Techne.Loom.Abstractions.TaskTracking.Model;

namespace Techne.Loom.Common.TaskTracking.Runtime;

public interface IExpressionCompiler
{
    ExpressionCompileResult Compile(ExpressionBinding binding, ExpressionDefinition definition, string field = "expression");
}

public sealed class ExpressionCompilerRouter : IExpressionCompiler
{
    private readonly CSharpExpressionCompiler _csharpCompiler;
    private readonly LuaExpressionCompiler _luaCompiler;

    // A runtime evaluator owns one verified catalog and one cache. Never reuse
    // a compiled predicate (which closes over its catalog) across workflows.
    internal ContextFieldCatalog? RuntimeCatalog { get; init; }

    public ExpressionCompilerRouter(
        CSharpExpressionCompiler? csharpCompiler = null,
        LuaExpressionCompiler? luaCompiler = null)
    {
        _csharpCompiler = csharpCompiler ?? new CSharpExpressionCompiler();
        _luaCompiler = luaCompiler ?? new LuaExpressionCompiler();
    }

    public ExpressionCompileResult CompileWithContextFieldCatalog(
        ExpressionBinding binding,
        ExpressionDefinition definition,
        ContextFieldCatalog catalog,
        string field = "expression")
    {
        if (string.Equals(binding.Language, ExpressionContract.CurrentLanguage, StringComparison.Ordinal))
        {
            return _csharpCompiler.CompileWithContextFieldCatalog(binding, definition, catalog, field);
        }

        if (string.Equals(binding.Language, LuaExpressionCompiler.Language, StringComparison.Ordinal))
        {
            return _luaCompiler.CompileWithContextFieldCatalog(binding, definition, catalog, field);
        }

        return Compile(binding, definition, field);
    }

    public ExpressionCompileResult Compile(ExpressionBinding binding, ExpressionDefinition definition, string field = "expression")
    {
        if (string.Equals(binding.Language, ExpressionContract.CurrentLanguage, StringComparison.Ordinal))
        {
            return _csharpCompiler.Compile(binding, definition, field);
        }

        if (string.Equals(binding.Language, LuaExpressionCompiler.Language, StringComparison.Ordinal))
        {
            return RuntimeCatalog is { } catalog
                ? _luaCompiler.CompileWithContextFieldCatalog(binding, definition, catalog, field)
                : _luaCompiler.Compile(binding, definition, field);
        }

        var feedback = new ExpressionCompileFeedback
        {
            Status = "failed",
            Language = binding.Language,
            LanguageVersion = binding.LanguageVersion,
            ContractId = binding.ContractId,
            ContractVersion = binding.ContractVersion,
            Field = field,
            DiagnosticCode = "LOOM.EXPR.ROUTER.UNSUPPORTED_LANGUAGE",
            DiagnosticCategory = "contract",
            Severity = "error",
            Message = $"Expression language '{binding.Language}' is not supported by this runtime.",
            SuggestedFix = "Use csharp for the current .NET runtime or translate the expression before changing runtime routes.",
            CompilerIdentity = "Techne.Loom.ExpressionCompilerRouter",
        };

        feedback.Diagnostics = [new ExpressionCompileDiagnostic
        {
            Code = feedback.DiagnosticCode,
            Category = feedback.DiagnosticCategory,
            Severity = feedback.Severity,
            Message = feedback.Message,
            SuggestedFix = feedback.SuggestedFix,
        }];
        feedback.DiagnosticCount = 1;
        feedback.Truncated = false;

        return ExpressionCompileResult.Failed(feedback);
    }
}
