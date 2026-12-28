using System.Text.Json;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;

using var catalogDocument = JsonDocument.Parse("""
    {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"ready","type":"boolean","nullable":false,"owner":"runtime","description":"Lua interop smoke field"}]}}
    """);
var catalog = ContextFieldCatalog.Parse(catalogDocument.RootElement, "Lua interop smoke");
var binding = new ExpressionBinding
{
    Language = ExpressionContract.LuaLanguage,
    LanguageVersion = ExpressionContract.LuaLanguageVersion,
    ContractId = ExpressionContract.LuaContractId,
    ContractVersion = ExpressionContract.LuaContractVersion,
    RequiredExpressionCapabilities = [ExpressionCapabilityIds.ContextGet],
    CompileFeedbackContract = ExpressionContract.DetailedCompileFeedbackContract,
};
var definition = new ExpressionDefinition
{
    Kind = "predicate",
    Source = "return ctx:get('ready') == true",
    ResultType = "bool",
};
var compiled = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(binding, definition, catalog);
if (!compiled.IsSuccess)
{
    throw new InvalidOperationException(compiled.Feedback.Message);
}
if (!string.Equals(compiled.Feedback.Status, "succeeded", StringComparison.Ordinal)
    || !string.Equals(compiled.Feedback.DiagnosticCode, "LOOM.EXPR.OK", StringComparison.Ordinal)
    || !compiled.Feedback.ReferencedSymbols.Contains("ctx:get('ready')", StringComparer.Ordinal))
{
    throw new InvalidOperationException("Lua compile feedback did not match the shared expression contract.");
}

var syntaxFailure = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
    binding,
    new ExpressionDefinition { Kind = "predicate", Source = "return )", ResultType = "bool" },
    catalog,
    "transition.guardExpression");
if (syntaxFailure.IsSuccess
    || !string.Equals(syntaxFailure.Feedback.DiagnosticCode, "LOOM.LUA.COMPILE.SYNTAX", StringComparison.Ordinal)
    || !string.Equals(syntaxFailure.Feedback.DiagnosticCategory, "syntax", StringComparison.Ordinal)
    || !string.Equals(syntaxFailure.Feedback.Field, "transition.guardExpression", StringComparison.Ordinal)
    || syntaxFailure.Feedback.SourceSpan is not { StartLine: 1, StartColumn: 1, EndLine: 1, EndColumn: 9 }
    || syntaxFailure.Feedback.Diagnostics.Single().SourceSpan is null)
{
    throw new InvalidOperationException($"Lua syntax failure did not map to structured compile feedback: success={syntaxFailure.IsSuccess}, code={syntaxFailure.Feedback.DiagnosticCode}, category={syntaxFailure.Feedback.DiagnosticCategory}, field={syntaxFailure.Feedback.Field}, message={syntaxFailure.Feedback.Message}");
}

var passed = compiled.Execute!(new ExpressionRuntimeContext(new Dictionary<string, object?>
{
    ["ready"] = true,
}));
var rejected = !compiled.Execute!(new ExpressionRuntimeContext(new Dictionary<string, object?>
{
    ["ready"] = false,
}));
if (!passed || !rejected)
{
    throw new InvalidOperationException("Shared Lua engine returned an unexpected predicate result.");
}

var authoringJson = LuaScriptEngineNative.EvaluateJson(
    "return loom.object({ready=ctx:get('ready'), items=loom.array({'a','b'}), optional=loom.null})",
    catalog,
    new ExpressionRuntimeContext(new Dictionary<string, object?> { ["ready"] = true }));
if (!string.Equals(authoringJson, "{\"items\":[\"a\",\"b\"],\"optional\":null,\"ready\":true}", StringComparison.Ordinal))
{
    throw new InvalidOperationException($"Lua authoring JSON mismatch: {authoringJson}");
}

var workflowArguments = new Dictionary<string, object?>(StringComparer.Ordinal)
{
    ["workflow"] = new Dictionary<string, object?>(StringComparer.Ordinal)
    {
        ["nodes"] = new object[]
        {
            new Dictionary<string, object?>(StringComparer.Ordinal) { ["name"] = "start" },
        },
        ["enabled"] = false,
        ["optional"] = null,
    },
};
var workflowJson = LuaScriptEngineNative.EvaluateAuthoringJson(
    "return loom.object({name=workflow.nodes[1].name, enabled=workflow.enabled, optional=workflow.optional})",
    workflowArguments);
if (!string.Equals(workflowJson, "{\"enabled\":false,\"name\":\"start\",\"optional\":null}", StringComparison.Ordinal))
{
    throw new InvalidOperationException($"Lua structured authoring input mismatch: {workflowJson}");
}

using var cancellation = new CancellationTokenSource();
cancellation.Cancel();
var cancellationObserved = false;
try
{
    LuaScriptEngineNative.EvaluatePredicate(
        "while true do end; return true",
        catalog,
        new ExpressionRuntimeContext(new Dictionary<string, object?> { ["ready"] = true }),
        cancellation.Token);
}
catch (OperationCanceledException exception) when (exception.CancellationToken == cancellation.Token)
{
    cancellationObserved = true;
}
if (!cancellationObserved)
{
    throw new InvalidOperationException("Lua evaluation did not observe .NET cancellation.");
}
var authoringCancellationObserved = false;
try
{
    LuaScriptEngineNative.EvaluateJson(
        "while true do end; return loom.object({})",
        catalog,
        new ExpressionRuntimeContext(new Dictionary<string, object?> { ["ready"] = true }),
        cancellation.Token);
}
catch (OperationCanceledException exception) when (exception.CancellationToken == cancellation.Token)
{
    authoringCancellationObserved = true;
}
if (!authoringCancellationObserved)
{
    throw new InvalidOperationException("Lua authoring evaluation did not observe .NET cancellation.");
}

Console.WriteLine("Lua 5.4 .NET C ABI interop passed: predicates, structured workflow inputs, authoring JSON, diagnostics, and cancellation matched.");
