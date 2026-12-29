using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;
using System.Text.Json;

namespace Techne.Loom.SkillOrchestrator.Tests;

public sealed class ExpressionCompilerRouterTests
{
    private static (ExpressionBinding Binding, ContextFieldCatalog Catalog) DecisionCatalog()
    {
        var binding = new ExpressionBinding
        {
            Language = ExpressionContract.LuaLanguage,
            LanguageVersion = ExpressionContract.LuaLanguageVersion,
            ContractId = ExpressionContract.LuaContractId,
            ContractVersion = ExpressionContract.LuaContractVersion,
            RequiredExpressionCapabilities = [ExpressionCapabilityIds.ContextGet, ExpressionCapabilityIds.ContextHas],
        };
        using var document = JsonDocument.Parse("""
            {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
              {"path":"approved","type":"string","nullable":false,"owner":"caller","description":"Decision"},
              {"path":"other","type":"string","nullable":false,"owner":"caller","description":"Other decision"},
              {"path":"items","type":"array","itemType":"string","nullable":false,"owner":"caller","description":"Items"}
            ]}}
            """);
        return (binding, ContextFieldCatalog.Parse(document.RootElement, "test"));
    }

    [Theory]
    // Static field validation must expose its code even when the CLI omits compile_feedback.
    [InlineData("return (ctx:has('absent')) == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED", null)]
    [InlineData("return (ctx:bool('absent')) == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED", null)]
    [InlineData("return (ctx:list('absent') ~= nil) == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED", null)]
    [InlineData("return (ctx:get([=[absent]=]) == 'x') == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED", null)]
    [InlineData("return (ctx:has('other')) == true", "LOOM.LUA.CAPABILITY.REQUIRED_MISSING", ExpressionCapabilityIds.ContextHas)]
    [InlineData("return (ctx:get('approved') == 'true') == true", "LOOM.LUA.CAPABILITY.REQUIRED_MISSING", ExpressionCapabilityIds.ContextGet)]
    [InlineData("return (ctx:bool('approved')) == true", "LOOM.LUA.CAPABILITY.REQUIRED_MISSING", ExpressionCapabilityIds.ContextGet)]
    [InlineData("return (ctx:list('items') ~= nil) == true", "LOOM.LUA.CAPABILITY.REQUIRED_MISSING", ExpressionCapabilityIds.ContextGet)]
    // Native errors already have a prefix, including unsigned or ill-typed comparisons.
    [InlineData("return (ctx:get('approved') and true) == true", "LOOM.LUA.EXPR.TYPE_MISMATCH", null)]
    [InlineData("return (ctx:list('items')) == true", "LOOM.LUA.EXPR.TYPE_MISMATCH", null)]
    [InlineData("return ctx:bool('approved')", "LOOM.LUA.EXPR.TYPE_MISMATCH", null)]
    [InlineData("return (ctx:get('approved') == false) == true", "LOOM.LUA.EXPR.TYPE_MISMATCH", null)]
    public void LuaDiagnosticCodeSurvivesCliFormattingExactlyOnce(string source, string code, string? omitCapability)
    {
        var (binding, catalog) = DecisionCatalog();
        if (omitCapability is not null)
        {
            binding.RequiredExpressionCapabilities.Remove(omitCapability);
        }
        var evaluator = new CSharpExpressionEvaluator(binding, catalog);
        var failure = Assert.Throws<CSharpExpressionException>(
            () => evaluator.EvaluateBoolean(source, new Dictionary<string, object?>()));
        var feedback = failure.Feedback;
        Assert.Equal(code, feedback.DiagnosticCode);
        Assert.StartsWith(code + ": ", feedback.Message, StringComparison.Ordinal);
        Assert.Equal(feedback.Message, Assert.Single(feedback.Diagnostics).Message);
        Assert.DoesNotContain("C#", failure.Message, StringComparison.Ordinal);
        Assert.Equal(failure.Message.IndexOf(code, StringComparison.Ordinal),
            failure.Message.LastIndexOf(code, StringComparison.Ordinal));
        Assert.Contains(feedback.Message, failure.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("return (ctx:has('approved') and ctx:bool('approved') and ctx:has('approved')) == true",
        "ctx:bool('approved')|ctx:has('approved')", true)]
    [InlineData("return (ctx:nonblank('approved') and ctx:text('other') == ctx:text('approved')) == true",
        "ctx:nonblank('approved')|ctx:text('approved')|ctx:text('other')", false)]
    [InlineData("-- ctx:has('absent')\nreturn (ctx:list('items') ~= nil and ctx:integer('other') > 0) == true",
        "ctx:integer('other')|ctx:list('items')", false)]
    [InlineData("return (ctx:get([=[approved]=]) == 'false') == true",
        "ctx:get('approved')", false)]
    public void LuaCompilationReportsOnlyDistinctTypedReadsAndTheirCapabilities(string source, string symbols, bool has)
    {
        var (binding, catalog) = DecisionCatalog();
        var result = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
            binding, new ExpressionDefinition { Source = source }, catalog, "transition:second/guardExpression");

        Assert.True(result.IsSuccess, result.Feedback.Message);
        Assert.Equal(symbols.Split('|'), result.Feedback.ReferencedSymbols);
        var capabilities = has
            ? new[] { ExpressionCapabilityIds.ContextGet, ExpressionCapabilityIds.ContextHas }
            : new[] { ExpressionCapabilityIds.ContextGet };
        Assert.Equal(capabilities, result.Feedback.Capabilities);
    }

    [Theory]
    [InlineData("ctx:bool('approved')", "false", "true")]
    [InlineData("ctx:integer('approved') > 5", "4", "10")]
    [InlineData("ctx:nonblank('approved')", " ", "ok")]
    [InlineData("ctx:get('approved') == 'true'", "false", "true")]
    public void CachedLuaPredicatesUseTheCurrentContextForEachEvaluation(string condition, string negative, string positive)
    {
        var (binding, catalog) = DecisionCatalog();
        var evaluator = new CSharpExpressionEvaluator(binding, catalog);
        var source = $"return ({condition}) == true";
        var context = new Dictionary<string, object?> { ["approved"] = negative };
        Assert.False(evaluator.EvaluateBoolean(source, context));
        context["approved"] = positive;
        Assert.True(evaluator.EvaluateBoolean(source, context));
        context["approved"] = negative;
        Assert.False(evaluator.EvaluateBoolean(source, context));
    }

    [Fact]
    public void LuaRuntimePredicatesUseTheVerifiedCatalogAndReadCurrentScalarValues()
    {
        static ContextFieldCatalog Parse(string path)
        {
            using var document = JsonDocument.Parse($$$"""
                {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"{{{path}}}","type":"string","nullable":false,"owner":"caller","description":"test"}]}}
                """);
            return ContextFieldCatalog.Parse(document.RootElement, "test");
        }

        var binding = new ExpressionBinding
        {
            Language = ExpressionContract.LuaLanguage,
            LanguageVersion = ExpressionContract.LuaLanguageVersion,
            ContractId = ExpressionContract.LuaContractId,
            ContractVersion = ExpressionContract.LuaContractVersion,
            RequiredExpressionCapabilities = [ExpressionCapabilityIds.ContextGet, ExpressionCapabilityIds.ContextHas],
        };
        var evaluator = new CSharpExpressionEvaluator(binding, Parse("approved"));
        var context = new Dictionary<string, object?> { ["approved"] = "false" };
        const string predicate = "return (ctx:has('approved') and ctx:bool('approved')) == true";

        Assert.False(evaluator.EvaluateBoolean(predicate, context));
        context["approved"] = "true";
        Assert.True(evaluator.EvaluateBoolean(predicate, context));

        var other = new CSharpExpressionEvaluator(binding, Parse("another"));
        var mismatch = Assert.Throws<CSharpExpressionException>(() => other.EvaluateBoolean(predicate, context));
        Assert.Equal("LOOM.LUA.CONTEXT.FIELD_UNDECLARED", mismatch.Feedback.DiagnosticCode);
        Assert.StartsWith("Lua expression evaluation failed", mismatch.Message, StringComparison.Ordinal);
        var unbound = new CSharpExpressionEvaluator(binding);
        var missing = Assert.Throws<CSharpExpressionException>(() => unbound.EvaluateBoolean(predicate, context));
        Assert.Equal("LOOM.LUA.CONTEXT.CATALOG_REQUIRED", missing.Feedback.DiagnosticCode);
    }

    [Fact]
    public void UnsupportedLanguageFailsThroughStructuredRouterFeedback()
    {
        var binding = new ExpressionBinding
        {
            Language = "cel",
            LanguageVersion = "1.0",
            ContractId = "loom.expression.cel",
            ContractVersion = "1",
            CompileFeedbackContract = ExpressionContract.DetailedCompileFeedbackContract,
        };

        var result = new ExpressionCompilerRouter().Compile(binding, new ExpressionDefinition { Source = "true" }, "validation.gates.ready/passExpression");

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.EXPR.ROUTER.UNSUPPORTED_LANGUAGE", result.Feedback.DiagnosticCode);
        Assert.Equal("contract", result.Feedback.DiagnosticCategory);
        Assert.Equal("validation.gates.ready/passExpression", result.Feedback.Field);
    }

    [Fact]
    public void LuaRequiresTheVersionedSharedContractAndCatalog()
    {
        var binding = new ExpressionBinding
        {
            Language = ExpressionContract.LuaLanguage,
            LanguageVersion = "5.3",
            ContractId = ExpressionContract.LuaContractId,
            ContractVersion = ExpressionContract.LuaContractVersion,
            CompileFeedbackContract = ExpressionContract.DetailedCompileFeedbackContract,
        };
        using var document = JsonDocument.Parse("""
            {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"ready","type":"boolean","nullable":false,"owner":"runtime","description":"test"}]}}
            """);
        var catalog = ContextFieldCatalog.Parse(document.RootElement, "test");

        var result = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
            binding,
            new ExpressionDefinition { Source = "return (true) == true" },
            catalog);

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CONTRACT.UNSUPPORTED_BINDING", result.Feedback.DiagnosticCode);
        Assert.Equal("failed", result.Feedback.Status);
        Assert.Single(result.Feedback.Diagnostics);
    }

    [Fact]
    public void LuaCompilationWithoutCatalogFailsClosed()
    {
        var binding = new ExpressionBinding
        {
            Language = ExpressionContract.LuaLanguage,
            LanguageVersion = ExpressionContract.LuaLanguageVersion,
            ContractId = ExpressionContract.LuaContractId,
            ContractVersion = ExpressionContract.LuaContractVersion,
            CompileFeedbackContract = ExpressionContract.DetailedCompileFeedbackContract,
        };

        var result = new ExpressionCompilerRouter().Compile(binding, new ExpressionDefinition { Source = "return (true) == true" });

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CONTEXT.CATALOG_REQUIRED", result.Feedback.DiagnosticCode);
    }

    [Theory]
    [InlineData("\n")]
    [InlineData("\r")]
    [InlineData("\n\r")]
    [InlineData("\r\n")]
    public void LuaRejectsUndeclaredLiteralContextPathsAndIgnoresCommentsAndStrings(string lineBreak)
    {
        var binding = new ExpressionBinding
        {
            Language = ExpressionContract.LuaLanguage,
            LanguageVersion = ExpressionContract.LuaLanguageVersion,
            ContractId = ExpressionContract.LuaContractId,
            ContractVersion = ExpressionContract.LuaContractVersion,
            RequiredExpressionCapabilities = [ExpressionCapabilityIds.ContextGet],
            CompileFeedbackContract = ExpressionContract.DetailedCompileFeedbackContract,
        };
        using var document = JsonDocument.Parse("""
            {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"ready","type":"boolean","nullable":false,"owner":"runtime","description":"test"}]}}
            """);
        var catalog = ContextFieldCatalog.Parse(document.RootElement, "test");
        var source = $"-- ctx:get('comment-only'){lineBreak}local text = [=[ctx:get('string-only')]=]{lineBreak}return (ctx:get('missing') == true) == true";

        var result = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
            binding,
            new ExpressionDefinition { Source = source },
            catalog);

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CONTEXT.FIELD_UNDECLARED", result.Feedback.DiagnosticCode);
        Assert.Contains("missing", result.Feedback.Message, StringComparison.Ordinal);
        Assert.Equal(3, result.Feedback.SourceSpan?.StartLine);
        Assert.Equal(17, result.Feedback.SourceSpan?.StartColumn);
        Assert.Equal(3, result.Feedback.SourceSpan?.EndLine);
        Assert.Equal(26, result.Feedback.SourceSpan?.EndColumn);
        Assert.Equal(result.Feedback.SourceSpan, result.Feedback.Diagnostics.Single().SourceSpan);
    }

    [Fact]
    public void LuaRequiresEachContextCapabilityDeclaredByTheRootBinding()
    {
        var binding = new ExpressionBinding
        {
            Language = ExpressionContract.LuaLanguage,
            LanguageVersion = ExpressionContract.LuaLanguageVersion,
            ContractId = ExpressionContract.LuaContractId,
            ContractVersion = ExpressionContract.LuaContractVersion,
            CompileFeedbackContract = ExpressionContract.DetailedCompileFeedbackContract,
        };
        using var document = JsonDocument.Parse("""
            {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"ready","type":"boolean","nullable":false,"owner":"runtime","description":"test"}]}}
            """);
        var catalog = ContextFieldCatalog.Parse(document.RootElement, "test");

        var result = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
            binding,
            new ExpressionDefinition { Source = "return (ctx:has('ready')) == true" },
            catalog);

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CAPABILITY.REQUIRED_MISSING", result.Feedback.DiagnosticCode);
        Assert.Equal("capability", result.Feedback.DiagnosticCategory);
        Assert.Contains(ExpressionCapabilityIds.ContextHas, result.Feedback.Message, StringComparison.Ordinal);
    }
}
