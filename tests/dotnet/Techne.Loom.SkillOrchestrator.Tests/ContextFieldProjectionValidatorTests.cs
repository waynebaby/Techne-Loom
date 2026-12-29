using System.Text.Json;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.SkillOrchestrator.Tests;

public sealed class ContextFieldProjectionValidatorTests
{
    [Fact]
    public void Validate_OutputBindingRequiresSameDeclaredType()
    {
        var catalog = CreateCatalog();
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["target"] = "$context:source",
            },
        });

        var diagnostic = Assert.Single(ContextFieldProjectionValidator.Validate(
            CreateInstance(transition),
            catalog,
            "test/contract.json"));

        Assert.Equal("LOOM.CONTEXT.PROJECTION.TYPE_MISMATCH", diagnostic.Code);
        Assert.Contains("source", diagnostic.Message, StringComparison.Ordinal);
        Assert.Contains("target", diagnostic.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Validate_LiteralUpdateMustMatchDestinationType()
    {
        var catalog = CreateCatalog();
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["updates"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["source"] = "not-a-boolean",
            },
        });

        var diagnostic = Assert.Single(ContextFieldProjectionValidator.Validate(
            CreateInstance(transition),
            catalog,
            "test/contract.json"));

        Assert.Equal("LOOM.CONTEXT.PROJECTION.VALUE_MISMATCH", diagnostic.Code);
        Assert.Contains("source", diagnostic.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Validate_DynamicOutputPathRequiresDeclarationWithoutGuessingProducerType()
    {
        var catalog = CreateCatalog();
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal), outputPath: "dynamic_result");

        var diagnostic = Assert.Single(ContextFieldProjectionValidator.Validate(
            CreateInstance(transition),
            catalog,
            "test/contract.json"));

        Assert.Equal("LOOM.CONTEXT.PROJECTION.TARGET_UNDECLARED", diagnostic.Code);
        Assert.Contains("dynamic_result", diagnostic.Message, StringComparison.Ordinal);
        Assert.Contains("Declare the destination context path", diagnostic.SuggestedFix, StringComparison.Ordinal);
    }



    [Fact]
    public void Validate_OutputBindingCannotReadSiblingDestination()
    {
        var catalog = CreateCatalog();
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["target"] = "$context:mirror",
                ["mirror"] = "copied",
            },
        });

        var diagnostics = ContextFieldProjectionValidator.Validate(CreateInstance(transition), catalog, "test/contract.json");

        Assert.Contains(diagnostics, diagnostic => diagnostic.Code == "LOOM.CONTEXT.PROJECTION.SOURCE_SIBLING_OUTPUT");
    }

    [Fact]
    public void Validate_RuntimeOwnedOutputPathIsRejectedOutsideWaitResume()
    {
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal), outputPath: "runtime_result");

        var diagnostic = Assert.Single(ContextFieldProjectionValidator.Validate(
            CreateInstance(transition),
            CreateCatalog(),
            "test/contract.json"));

        Assert.Equal("LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED", diagnostic.Code);
        Assert.Contains("runtime_result", diagnostic.Message, StringComparison.Ordinal);
        Assert.Equal("transition:transition.test/outputPath", diagnostic.Location);
    }

    [Fact]
    public void Validate_RuntimeOwnedOutputBindingIsRejectedOutsideWaitResume()
    {
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["runtime_result"] = "written",
            },
        });

        var diagnostic = Assert.Single(ContextFieldProjectionValidator.Validate(
            CreateInstance(transition),
            CreateCatalog(),
            "test/contract.json"));

        Assert.Equal("LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED", diagnostic.Code);
        Assert.Equal("transition:transition.test/outputBindings/runtime_result", diagnostic.Location);
    }

    [Fact]
    public void Validate_LocalWritesAreRuntimeOwnedAndDuplicateExternalTargetsAreReportedOnce()
    {
        var transition = CreateTransition(new(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?> { ["runtime_result"] = "$result" },
        }, outputPath: "runtime_result");
        var local = transition with { StepKind = WorkflowStepKind.ToolCall };
        Assert.Empty(ContextFieldProjectionValidator.Validate(CreateInstance(local), CreateCatalog(), "test/contract.json"));
        var error = Assert.Single(ContextFieldProjectionValidator.Validate(CreateInstance(transition), CreateCatalog(), "test/contract.json"));
        Assert.Equal("LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED", error.Code);
    }

    [Fact]
    public void Validate_WaitResumeMayProjectRuntimeOwnedOutput()
    {
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["runtime_result"] = "$result",
            },
        }) with { StepKind = WorkflowStepKind.WaitResume };

        Assert.Empty(ContextFieldProjectionValidator.Validate(CreateInstance(transition), CreateCatalog(), "test/contract.json"));
    }

    [Fact]
    public void Validate_IdenticalRuntimeContextPassThroughDoesNotWriteOwnedField()
    {
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["runtime_result"] = "$context:runtime_result",
            },
        });

        Assert.Empty(ContextFieldProjectionValidator.Validate(CreateInstance(transition), CreateCatalog(), "test/contract.json"));
    }

    [Theory]
    [InlineData("plan.evidence_review", "plan.route_gate_review")]
    [InlineData("plan.route_gate_review", "plan.evidence_review")]
    public void DeclaredPlanReviewsAreWritableWithoutReplacingTheirRuntimeContainer(string outputPath, string binding)
    {
        // The .NET enhancement template uses these agent-owned leaves under runtime-owned plan.
        var catalog = CreateCatalog();
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["resumeOutputKey"] = "summary",
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                [binding] = "$context:mirror",
            },
        }, outputPath);
        var instance = CreateInstance(transition);
        var plan = new Dictionary<string, object?>(StringComparer.Ordinal) { ["stamp"] = "preserved" };
        instance.Context["plan"] = plan;
        instance.Context["mirror"] = "route review";
        var payload = new Dictionary<string, object?>(StringComparer.Ordinal) { ["summary"] = "reviewed" };

        Assert.Empty(ContextFieldProjectionValidator.Validate(instance, catalog, "contract.json"));
        var admission = ContextFieldRuntimeValidator.ValidateResumeProjection(
            instance, catalog, transition.Id, payload, "workflow.json");

        Assert.Equal("reviewed", admission.Payload!["summary"]);
        Assert.Empty(admission.Warnings);
        Assert.Equal("preserved", Assert.Single(plan).Value);
    }

    [Theory]
    [InlineData("plan", "plan")]
    [InlineData("plan.stamp", "plan.stamp")]
    [InlineData("plan.undeclared", "plan")]
    [InlineData("plan.review", "plan.review.receipt")]
    [InlineData("runtime_map.entry", "runtime_map.entry")]
    public void CompileAndResumeRejectProtectedOutputPathsAndBindings(string path, string protectedPath)
    {
        var catalog = CreateCatalog();
        foreach (var asBinding in new[] { false, true })
        {
            var parameters = new Dictionary<string, object?>(StringComparer.Ordinal) { ["resumeOutputKey"] = "summary" };
            if (asBinding)
            {
                parameters["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal) { [path] = "$result" };
            }

            var transition = CreateTransition(parameters, asBinding ? null : path);
            var instance = CreateInstance(transition);
            var location = asBinding ? $"outputBindings/{path}" : "outputPath";
            var diagnostics = ContextFieldProjectionValidator.Validate(instance, catalog, "contract.json");
            var diagnostic = Assert.Single(diagnostics, item => item.Code == "LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED");
            Assert.Equal($"transition:{transition.Id}/{location}", diagnostic.Location);
            Assert.Contains($"runtime-owned context field '{protectedPath}'", diagnostic.Message, StringComparison.Ordinal);

            var payload = new Dictionary<string, object?>(StringComparer.Ordinal) { ["summary"] = "untrusted" };
            var error = Assert.Throws<InvalidOperationException>(() => ContextFieldRuntimeValidator.ValidateResumeProjection(
                instance, catalog, transition.Id, payload, "workflow.json"));
            Assert.Contains($"runtime-owned context field '{protectedPath}'", error.Message, StringComparison.Ordinal);
            Assert.Empty(instance.Context);
        }
    }

    [Fact]
    public void DeclaredPlanReviewDoesNotAuthorizeRuntimeSiblingInResumePayload()
    {
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["resumeOutputKey"] = "summary",
        }, "plan.evidence_review");
        var instance = CreateInstance(transition);
        var payload = new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["summary"] = "reviewed",
            ["plan"] = new Dictionary<string, object?> { ["stamp"] = "injected" },
        };

        var error = Assert.Throws<InvalidOperationException>(() => ContextFieldRuntimeValidator.ValidateResumeProjection(
            instance, CreateCatalog(), transition.Id, payload, "workflow.json"));
        Assert.Contains("runtime-owned context field 'plan'", error.Message, StringComparison.Ordinal);
        Assert.Empty(instance.Context);
    }

    private static ContextFieldCatalog CreateCatalog()
    {
        using var document = JsonDocument.Parse(
            """
            {
              "name": "projection-test",
              "inputs": {},
              "outputs": {},
              "default_assumptions": {},
              "context_fields": {
                "schemaVersion": "loom.context-fields.v1",
                "fields": [
                  {"path":"source","type":"boolean","nullable":false,"owner":"caller","description":"Source value."},
                  {"path":"target","type":"string","nullable":false,"owner":"agent","description":"Projected value."},
                  {"path":"runtime_result","type":"string","nullable":false,"owner":"runtime","description":"Runtime-owned result."},
                  {"path":"plan","type":"object","nullable":false,"owner":"runtime","description":"Runtime container."},
                  {"path":"plan.evidence_review","type":"string","nullable":false,"owner":"agent","description":"Evidence review."},
                  {"path":"plan.route_gate_review","type":"string","nullable":false,"owner":"agent","description":"Route review."},
                  {"path":"plan.stamp","type":"string","nullable":false,"owner":"runtime","description":"Runtime sibling."},
                  {"path":"plan.review","type":"object","nullable":false,"owner":"agent","description":"Review subtree."},
                  {"path":"plan.review.receipt","type":"string","nullable":false,"owner":"runtime","description":"Protected receipt."},
                  {"path":"runtime_map","type":"object","valueType":"string","nullable":false,"owner":"runtime","description":"Protected map."},
                  {"path":"mirror","type":"string","nullable":false,"owner":"agent","description":"Sibling projection."}
                ]
              }
            }
            """);
        return ContextFieldCatalog.Parse(document.RootElement, "test/contract.json");
    }

    private static WorkflowInstance CreateInstance(CommandTransition transition)
        => new()
        {
            Nodes = new Dictionary<string, ITaskNode>(StringComparer.Ordinal)
            {
                [transition.Id] = transition,
            },
        };

    private static CommandTransition CreateTransition(Dictionary<string, object?> parameters, string? outputPath = null)
        => new()
        {
            Id = "transition.test",
            StepKind = WorkflowStepKind.SubagentCall,
            OutputPath = outputPath,
            Command = new CommandInvocation
            {
                Name = "test",
                Kind = CommandInvocationKind.NativeCode,
                Parameters = parameters,
            },
        };
    [Fact]
    public void Validate_UnknownOutputBindingMarkerIsRejectedForStringTargets()
    {
        var catalog = CreateCatalog();
        var transition = CreateTransition(new Dictionary<string, object?>(StringComparer.Ordinal)
        {
            ["outputBindings"] = new Dictionary<string, object?>(StringComparer.Ordinal)
            {
                ["target"] = "$reslt",
            },
        });

        var diagnostic = Assert.Single(ContextFieldProjectionValidator.Validate(
            CreateInstance(transition),
            catalog,
            "test/contract.json"));

        Assert.Equal("LOOM.CONTEXT.PROJECTION.SOURCE_UNSUPPORTED", diagnostic.Code);
        Assert.Contains("unsupported output binding expression", diagnostic.Message, StringComparison.Ordinal);
    }
}
