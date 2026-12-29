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
    Source = "return (ctx:get('ready')) == true",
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

foreach (var (source, expected) in new[]
{
    ("return (ctx:bool('ready')) == true", "LOOM.EXPR.OK"),
    ("-- ignored\rreturn (ctx:bool([=[\n\rready]=])) == true", "LOOM.EXPR.OK"),
    ("return (ctx:bool([[\r\rready]])) == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED"),
    ("return (ctx:get('ready') == 'true') == true", "LOOM.LUA.EXPR.TYPE_MISMATCH"),
    ("return (ctx:integer('ready') == 1) == true", "LOOM.LUA.EXPR.TYPE_MISMATCH"),
    ("return (ctx:bool('missing')) == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED"),
    ("return (ctx:text('ready') == false) == true", "LOOM.LUA.EXPR.TYPE_MISMATCH"),
    ("return (ctx:text('missing') == 'false') == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED"),
    ("return (ctx:integer('missing') == 1) == true", "LOOM.LUA.CONTEXT.FIELD_UNDECLARED"),
})
{
    var result = new ExpressionCompilerRouter().CompileWithContextFieldCatalog(
        binding, new ExpressionDefinition { Kind = "predicate", Source = source, ResultType = "bool" }, catalog);
    if (result.Feedback.DiagnosticCode != expected
        || result.IsSuccess != (expected == "LOOM.EXPR.OK")
        || (result.IsSuccess && (!result.Feedback.Capabilities.Contains(ExpressionCapabilityIds.ContextGet)
            || !result.Feedback.ReferencedSymbols.Contains("ctx:bool('ready')"))))
    {
        throw new InvalidOperationException($"Unexpected scalar read feedback for {source}: {result.Feedback.Message}");
    }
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

var vectorRoot = Path.Combine(AppContext.BaseDirectory, "vectors");
var emittedVectorChecks = new List<object>();
var vectorSnapshots = new Dictionary<string, string>(StringComparer.Ordinal);
var vectorIds = new[] { "D01", "D02", "D03" };
foreach (var caseId in vectorIds)
{
    var vectorText = File.ReadAllText(Path.Combine(vectorRoot, $"{caseId}.json"));
    vectorSnapshots.Add(caseId, vectorText);
    using var vectorDocument = JsonDocument.Parse(vectorText);
    foreach (var vectorCase in vectorDocument.RootElement.GetProperty("cases").EnumerateArray())
    {
        var caseName = vectorCase.GetProperty("name").GetString()!;
        var fieldDefinitions = vectorCase.GetProperty("fields").EnumerateArray().Select(field =>
        {
            var definition = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["path"] = field.GetProperty("path").GetString(),
                ["type"] = field.GetProperty("kind").GetString(),
                ["nullable"] = field.GetProperty("nullable").GetBoolean(),
                ["owner"] = "runtime",
                ["description"] = $"Shared Lua vector {caseId}/{caseName}",
            };
            if (field.TryGetProperty("itemType", out var itemType))
                definition["itemType"] = itemType.GetString();
            if (field.TryGetProperty("valueType", out var valueType))
                definition["valueType"] = valueType.GetString();
            return definition;
        }).ToArray();
        if (fieldDefinitions.Length == 0)
        {
            fieldDefinitions =
            [
                new Dictionary<string, object?>(StringComparer.Ordinal)
                {
                    ["path"] = "unused",
                    ["type"] = "string",
                    ["nullable"] = true,
                    ["owner"] = "runtime",
                    ["description"] = $"Unused field for empty Lua vector catalog {caseId}/{caseName}",
                },
            ];
        }
        var catalogJson = JsonSerializer.Serialize(new
        {
            context_fields = new
            {
                schemaVersion = ContextFieldCatalog.CurrentSchemaVersion,
                fields = fieldDefinitions,
            },
        });
        using var catalogDocumentForVector = JsonDocument.Parse(catalogJson);
        var vectorCatalog = ContextFieldCatalog.Parse(catalogDocumentForVector.RootElement, $"Lua vector {caseId}/{caseName}");
        var vectorContext = ToContext(vectorCase.GetProperty("context"));
        foreach (var (check, checkIndex) in vectorCase.GetProperty("checks").EnumerateArray().Select((check, index) => (check, index)))
        {
            var source = check.GetProperty("source").GetString()!;
            var expected = check.GetProperty("expected");
            var expectedKind = expected.GetProperty("kind").GetString();
            if (expectedKind == "error")
            {
                var operation = check.TryGetProperty("operation", out var operationElement) ? operationElement.GetString() : "predicate";
                try
                {
                    if (operation == "json")
                        _ = LuaScriptEngineNative.EvaluateJson(source, vectorCatalog, new ExpressionRuntimeContext(vectorContext));
                    else
                        _ = LuaScriptEngineNative.EvaluatePredicate(source, vectorCatalog, new ExpressionRuntimeContext(vectorContext));
                }
                catch (Exception exception) when (exception.Message.Contains(expected.GetProperty("contains").GetString()!, StringComparison.Ordinal))
                {
                    var diagnosticCode = expected.GetProperty("contains").GetString()!.Split(':', 2)[0];
                    emittedVectorChecks.Add(new
                    {
                        case_id = caseId,
                        case_name = caseName,
                        check_index = checkIndex,
                        kind = "error",
                        diagnostic_code = diagnosticCode,
                    });
                    continue;
                }
                throw new InvalidOperationException($"{caseId}/{caseName}: evaluation succeeded when a diagnostic was expected.");
            }

            try
            {
                if (expectedKind == "boolean")
                {
                    var actual = LuaScriptEngineNative.EvaluatePredicate(source, vectorCatalog, new ExpressionRuntimeContext(vectorContext));
                    if (actual != expected.GetProperty("value").GetBoolean())
                        throw new InvalidOperationException($"Expected {expected.GetProperty("value")} but received {actual}.");
                    emittedVectorChecks.Add(new
                    {
                        case_id = caseId,
                        case_name = caseName,
                        check_index = checkIndex,
                        kind = "boolean",
                        value = actual,
                    });
                }
                else if (expectedKind == "json")
                {
                    var actual = LuaScriptEngineNative.EvaluateJson(source, vectorCatalog, new ExpressionRuntimeContext(vectorContext));
                    if (!string.Equals(actual, expected.GetProperty("value").GetString(), StringComparison.Ordinal))
                        throw new InvalidOperationException($"Expected {expected.GetProperty("value")} but received {actual}.");
                    using var actualJson = JsonDocument.Parse(actual);
                    emittedVectorChecks.Add(new
                    {
                        case_id = caseId,
                        case_name = caseName,
                        check_index = checkIndex,
                        kind = "json",
                        value = actualJson.RootElement.Clone(),
                    });
                }
                else
                {
                    throw new InvalidOperationException($"Unknown vector expectation '{expectedKind}'.");
                }
            }
            catch (Exception exception)
            {
                throw new InvalidOperationException($"{caseId}/{caseName}: vector check failed: {exception.Message}", exception);
            }
        }
    }
}
var vectorResultsPath = Environment.GetEnvironmentVariable("LOOM_VECTOR_RESULTS");
if (!string.IsNullOrWhiteSpace(vectorResultsPath))
{
    var fullVectorResultsPath = Path.GetFullPath(vectorResultsPath);
    if (File.Exists(fullVectorResultsPath))
        throw new InvalidOperationException($"Refusing to overwrite vector results: {fullVectorResultsPath}");
    Directory.CreateDirectory(Path.GetDirectoryName(fullVectorResultsPath)!);
    var vectorResults = new
    {
        schema_version = "loom.lua-vector-results.v1",
        runtime = "dotnet-c-abi",
        vector_ids = vectorIds,
        vector_snapshots = vectorSnapshots,
        checks = emittedVectorChecks,
    };
    File.WriteAllText(fullVectorResultsPath, JsonSerializer.Serialize(vectorResults, new JsonSerializerOptions { WriteIndented = true }) + Environment.NewLine);
}
Console.WriteLine("Shared D01-D03 Lua conformance vectors passed in the .NET C ABI host.");

static Dictionary<string, object?> ToContext(JsonElement element)
{
    return element.EnumerateObject().ToDictionary(property => property.Name, property => ToValue(property.Value), StringComparer.Ordinal);
}

static object? ToValue(JsonElement element) => element.ValueKind switch
{
    JsonValueKind.Object => ToContext(element),
    JsonValueKind.Array => element.EnumerateArray().Select(ToValue).ToArray(),
    JsonValueKind.String => element.GetString(),
    JsonValueKind.Number when element.TryGetInt64(out var integer) => integer,
    JsonValueKind.Number when element.TryGetUInt64(out var unsignedInteger) => unsignedInteger,
    JsonValueKind.Number => element.GetDouble(),
    JsonValueKind.True => true,
    JsonValueKind.False => false,
    JsonValueKind.Null => null,
    _ => throw new InvalidOperationException($"Unsupported vector JSON value {element.ValueKind}."),
};


Console.WriteLine("Lua 5.4 .NET C ABI interop passed: predicates, structured workflow inputs, authoring JSON, diagnostics, and cancellation matched.");
