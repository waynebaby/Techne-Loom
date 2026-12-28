using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;
using System.Text.Json;

namespace Techne.Loom.SkillOrchestrator.Tests;

public sealed class ExpressionCompilerRouterTests
{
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
            new ExpressionDefinition { Source = "return true" },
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

        var result = new ExpressionCompilerRouter().Compile(binding, new ExpressionDefinition { Source = "return true" });

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CONTEXT.CATALOG_REQUIRED", result.Feedback.DiagnosticCode);
    }

    [Fact]
    public void LuaRejectsUndeclaredLiteralContextPathsAndIgnoresCommentsAndStrings()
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
        const string source = "--[=[ ctx:get('comment-only') ]=]\nlocal text = [=[ctx:get('string-only')]=]\nreturn ctx:get('missing') == true";

        var result = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
            binding,
            new ExpressionDefinition { Source = source },
            catalog);

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CONTEXT.FIELD_UNDECLARED", result.Feedback.DiagnosticCode);
        Assert.Contains("missing", result.Feedback.Message, StringComparison.Ordinal);
        Assert.Equal(3, result.Feedback.SourceSpan?.StartLine);
        Assert.Equal(16, result.Feedback.SourceSpan?.StartColumn);
        Assert.Equal(3, result.Feedback.SourceSpan?.EndLine);
        Assert.Equal(25, result.Feedback.SourceSpan?.EndColumn);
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
            new ExpressionDefinition { Source = "return ctx:has('ready')" },
            catalog);

        Assert.False(result.IsSuccess);
        Assert.Equal("LOOM.LUA.CAPABILITY.REQUIRED_MISSING", result.Feedback.DiagnosticCode);
        Assert.Equal("capability", result.Feedback.DiagnosticCategory);
        Assert.Contains(ExpressionCapabilityIds.ContextHas, result.Feedback.Message, StringComparison.Ordinal);
    }
}
