using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;
using System.Text.Json;

namespace Techne.Loom.SkillOrchestrator.Tests;

public sealed class ExpressionCompilerRouterTests
{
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
