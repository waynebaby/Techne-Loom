using System.Text.Json;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.SkillOrchestrator.Tests;

public sealed class LuaWorkflowScriptHostTests
{
    [Fact]
    public void ScriptBindingPolicyKeepsCSharpDefaultAndRejectsUnknownContracts()
    {
        var defaultBinding = new WorkflowScriptBinding();
        Assert.False(WorkflowScriptBindingPolicy.IsLua(defaultBinding));
        Assert.True(WorkflowScriptBindingPolicy.IsLua(new WorkflowScriptBinding
        {
            Language = WorkflowScriptContract.LuaLanguage,
            LanguageVersion = WorkflowScriptContract.LuaLanguageVersion,
        }));
        Assert.Throws<InvalidOperationException>(() => WorkflowScriptBindingPolicy.EnsureSupported(new WorkflowScriptBinding
        {
            Language = WorkflowScriptContract.LuaLanguage,
            LanguageVersion = "5.3",
        }));
        Assert.Throws<InvalidOperationException>(() => WorkflowScriptBindingPolicy.EnsureSupported(new WorkflowScriptBinding
        {
            ContractVersion = "2",
        }));
    }

    [Fact]
    public async Task BuilderExecutesLocalLuaEntryPointAndReturnsCanonicalTypedJson()
    {
        var (catalog, context) = CreateContext();
        const string source = """
            local function Build(input)
                return loom.object({
                    instanceId = 'workflow.lua',
                    runtimeBinding = input.runtimeBinding,
                    runtimeVersion = input.runtimeVersion,
                    startNodeId = 'state.start',
                    currentNodeId = 'state.start',
                    status = 'readyToStart',
                    nodes = loom.object({
                        ['state.start'] = loom.object({
                            ['$kind'] = 'state',
                            id = 'state.start',
                            name = 'Start',
                            description = 'Lua builder test',
                            workflowPhase = 'phase.01'
                        })
                    }),
                    context = loom.object({}),
                    history = loom.array({}),
                    activeWaitGroups = loom.array({}),
                    fanoutCancellationSignals = loom.array({})
                })
            end
            """;
        var scriptFile = Path.Combine(Path.GetTempPath(), $"loom-lua-builder-{Guid.NewGuid():N}.lua");
        await File.WriteAllTextAsync(scriptFile, source);
        try
        {
            var result = await new LuaWorkflowScriptHost().ExecuteBuilderAsync(scriptFile, catalog, context);

            Assert.True(result.IsSuccess, result.Feedback.Error);
            Assert.Equal("Build", result.Feedback.EntryPoint);
            Assert.Equal("workflow.lua", result.Value?.InstanceId);
            Assert.Equal("rust-so", result.Value?.RuntimeBinding);
            Assert.NotNull(result.Value);
            Assert.Contains("state.start", result.Value!.Nodes.Keys);
        }
        finally
        {
            File.Delete(scriptFile);
        }
    }

    [Fact]
    public async Task EditorAndVerifierExecuteTheirNamedLuaEntryPoints()
    {
        var (catalog, context) = CreateContext();
        var editScript = Path.Combine(Path.GetTempPath(), $"loom-lua-editor-{Guid.NewGuid():N}.lua");
        var verifyScript = Path.Combine(Path.GetTempPath(), $"loom-lua-verifier-{Guid.NewGuid():N}.lua");
        await File.WriteAllTextAsync(editScript, """
            local function Edit(workflow, input)
                workflow.runtimeBinding = input.runtimeBinding
                return loom.object(workflow)
            end
            """);
        await File.WriteAllTextAsync(verifyScript, """
            local function Verify(actual, reference, model)
                local passed = actual.score == reference.score and actual.score == model.expectedScore
                return loom.object({passed=passed, checks=loom.array({'score'})})
            end
            """);

        try
        {
            var host = new LuaWorkflowScriptHost();
            var edited = await host.ExecuteEditorAsync(editScript, catalog, context);
            var verified = await host.ExecuteVerifierAsync(verifyScript, catalog, context);

            Assert.True(edited.IsSuccess, edited.Feedback.Error);
            Assert.Equal("Edit", edited.Feedback.EntryPoint);
            Assert.Equal("rust-so", edited.Value?.RuntimeBinding);
            Assert.True(verified.IsSuccess, verified.Feedback.Error);
            Assert.Equal("Verify", verified.Feedback.EntryPoint);
            Assert.True(verified.Value?.Passed);
            Assert.Equal(["score"], verified.Value?.Checks);
        }
        finally
        {
            File.Delete(editScript);
            File.Delete(verifyScript);
        }
    }

    [Fact]
    public async Task BuilderRejectsJsonThatCannotDeserializeToWorkflowInstance()
    {
        var (catalog, context) = CreateContext();
        var scriptFile = Path.Combine(Path.GetTempPath(), $"loom-lua-invalid-builder-{Guid.NewGuid():N}.lua");
        await File.WriteAllTextAsync(scriptFile, "local function Build(input) return loom.array({'unexpected'}) end");
        try
        {
            var result = await new LuaWorkflowScriptHost().ExecuteBuilderAsync(scriptFile, catalog, context);

            Assert.False(result.IsSuccess);
            Assert.Equal("LOOM.SCRIPT.CONTRACT.INVALID_RETURN", result.Feedback.DiagnosticCode);
            Assert.Null(result.Value);
        }
        finally
        {
            File.Delete(scriptFile);
        }
    }

    [Fact]
    public async Task StructuredBuilderHostSupportsWorkflowInputObjectArrays()
    {
        var scriptFile = Path.Combine(Path.GetTempPath(), $"loom-lua-structured-builder-{Guid.NewGuid():N}.lua");
        await File.WriteAllTextAsync(scriptFile, """
            local function Build(input)
                return loom.object({
                    instanceId = 'workflow.structured',
                    runtimeBinding = input.runtimeBinding,
                    runtimeVersion = input.runtimeVersion,
                    startNodeId = 'state.start',
                    currentNodeId = 'state.start',
                    status = 'readyToStart',
                    nodes = loom.object({
                        ['state.start'] = loom.object({
                            ['$kind'] = 'state',
                            id = 'state.start',
                            name = input.context.items[1].name,
                            description = 'Structured input test',
                            workflowPhase = 'phase.01'
                        })
                    }),
                    context = loom.object({}),
                    history = loom.array({}),
                    activeWaitGroups = loom.array({}),
                    fanoutCancellationSignals = loom.array({})
                })
            end
            """);
        try
        {
            var input = new WorkflowScriptInput
            {
                RuntimeBinding = "rust-so",
                RuntimeVersion = "1.2.3",
                Context = new Dictionary<string, object?>(StringComparer.Ordinal)
                {
                    ["items"] = new object[]
                    {
                        new Dictionary<string, object?>(StringComparer.Ordinal) { ["name"] = "Array backed state" },
                    },
                },
            };

            var result = await new LuaWorkflowScriptHost().ExecuteBuilderAsync(scriptFile, input);

            Assert.True(result.IsSuccess, result.Feedback.Error);
            Assert.Equal("workflow.structured", result.Value?.InstanceId);
            Assert.Equal("Array backed state", result.Value?.Nodes["state.start"].Name);
        }
        finally
        {
            File.Delete(scriptFile);
        }
    }

    private static (ContextFieldCatalog Catalog, ExpressionRuntimeContext Context) CreateContext()
    {
        using var contract = JsonDocument.Parse("""
            {"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
              {"path":"script","type":"object","nullable":false,"owner":"runtime","description":"Lua host input","valueType":"object"},
              {"path":"script.input","type":"object","nullable":false,"owner":"runtime","description":"Builder input","valueType":"object"},
              {"path":"script.input.runtimeBinding","type":"string","nullable":false,"owner":"runtime","description":"Runtime binding"},
              {"path":"script.input.runtimeVersion","type":"string","nullable":true,"owner":"runtime","description":"Runtime version"},
              {"path":"script.workflow","type":"object","nullable":false,"owner":"runtime","description":"Workflow edit input","valueType":"object"},
              {"path":"script.workflow.runtimeBinding","type":"string","nullable":false,"owner":"runtime","description":"Runtime binding"},
              {"path":"script.actual","type":"object","nullable":false,"owner":"runtime","description":"Actual result","valueType":"object"},
              {"path":"script.actual.score","type":"integer","nullable":false,"owner":"runtime","description":"Actual score"},
              {"path":"script.reference","type":"object","nullable":false,"owner":"runtime","description":"Reference result","valueType":"object"},
              {"path":"script.reference.score","type":"integer","nullable":false,"owner":"runtime","description":"Reference score"},
              {"path":"script.model","type":"object","nullable":false,"owner":"runtime","description":"Verifier model","valueType":"object"},
              {"path":"script.model.expectedScore","type":"integer","nullable":false,"owner":"runtime","description":"Expected score"}
            ]}}
            """);
        var catalog = ContextFieldCatalog.Parse(contract.RootElement, "Lua host test");
        var context = new ExpressionRuntimeContext(new Dictionary<string, object?>
        {
            ["script"] = new Dictionary<string, object?>
            {
                ["input"] = new Dictionary<string, object?>
                {
                    ["runtimeBinding"] = "rust-so",
                    ["runtimeVersion"] = "1.2.3",
                },
                ["workflow"] = new Dictionary<string, object?>
                {
                    ["runtimeBinding"] = "dotnet-so",
                },
                ["actual"] = new Dictionary<string, object?> { ["score"] = 7 },
                ["reference"] = new Dictionary<string, object?> { ["score"] = 7 },
                ["model"] = new Dictionary<string, object?> { ["expectedScore"] = 7 },
            },
        });
        return (catalog, context);
    }
}
