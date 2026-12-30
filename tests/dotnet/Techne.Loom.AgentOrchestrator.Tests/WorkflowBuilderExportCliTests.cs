using System.Diagnostics;
using Techne.Loom.Abstractions.TaskTracking.Model;
using Techne.Loom.Common.TaskTracking.Runtime;

namespace Techne.Loom.AgentOrchestrator.Tests;

public sealed class WorkflowBuilderExportCliTests
{
    [Fact]
    public async Task LuaBindingRoutesEditThroughLuaHost()
    {
        var root = Directory.CreateTempSubdirectory("loom-ao-lua-binding-").FullName;
        try
        {
            var demoResult = await RunCliAsync($"--schema-demo-output \"{root}\"");
            Assert.True(demoResult.ExitCode == 0, demoResult.StdOut + demoResult.StdErr);
            var demo = Path.Combine(root, "workflow.demo.json");
            var script = Path.Combine(root, "edit.lua");
            var verifier = Path.Combine(root, "verify.lua");
            var input = Path.Combine(root, "input.json");
            var output = Path.Combine(root, "sample-skill--lua-candidate.json");
            var verification = Path.Combine(root, "verification.json");
            await File.WriteAllTextAsync(script, "local function Edit(workflow, input) return loom.object(workflow) end");
            await File.WriteAllTextAsync(verifier, "local function Verify(actual, reference, model) return loom.object({passed = true, testCases = loom.array({loom.object({id = 'lua-verifier', name = 'Lua verifier', passed = true})})}) end");
            await File.WriteAllTextAsync(input, "{\"runtimeBinding\":\"dotnet-ao\",\"scriptBinding\":{\"language\":\"lua\",\"languageVersion\":\"5.4\"}}");

            var result = await RunCliAsync($"--workflow-script --mode edit --script-file \"{script}\" --input-file \"{input}\" --base-workflow-file \"{demo}\" --output-file \"{output}\" --verify-script \"{verifier}\" --reference-workflow-file \"{demo}\" --verification-output-file \"{verification}\"");

            Assert.Equal(0, result.ExitCode);
            Assert.Equal(WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(demo)).OwnerSkillSlug, WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(output)).OwnerSkillSlug);
            Assert.Contains("lua-verifier", await File.ReadAllTextAsync(verification), StringComparison.Ordinal);
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    [Fact]
    public async Task LuaVerifierCannotClaimRuntimeEvidence()
    {
        var root = Directory.CreateTempSubdirectory("loom-ao-lua-evidence-").FullName;
        try
        {
            var demoResult = await RunCliAsync($"--schema-demo-output \"{root}\"");
            Assert.True(demoResult.ExitCode == 0, demoResult.StdOut + demoResult.StdErr);
            var demo = Path.Combine(root, "workflow.demo.json");
            var script = Path.Combine(root, "edit.lua");
            var verifier = Path.Combine(root, "verify.lua");
            var input = Path.Combine(root, "input.json");
            var output = Path.Combine(root, "sample-skill--lua-candidate.json");
            var verification = Path.Combine(root, "verification.json");
            await File.WriteAllTextAsync(script, "local function Edit(workflow, input) return loom.object(workflow) end");
            await File.WriteAllTextAsync(verifier, "local function Verify(actual, reference, model) return loom.object({passed=true, runtimeEvidenceObserved=true}) end");
            await File.WriteAllTextAsync(input, "{\"runtimeBinding\":\"dotnet-ao\",\"scriptBinding\":{\"language\":\"lua\",\"languageVersion\":\"5.4\"}}");

            var result = await RunCliAsync($"--workflow-script --mode edit --script-file \"{script}\" --input-file \"{input}\" --base-workflow-file \"{demo}\" --output-file \"{output}\" --verify-script \"{verifier}\" --reference-workflow-file \"{demo}\" --verification-output-file \"{verification}\"");

            Assert.NotEqual(0, result.ExitCode);
            Assert.Contains("cannot claim runtime evidence", result.StdOut + result.StdErr, StringComparison.OrdinalIgnoreCase);
            Assert.False(File.Exists(output));
            Assert.False(File.Exists(verification));
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    [Fact]
    public async Task ExportMode_ProducesAndExecutesEditScriptAgainstExternalDraft()
    {
        var testDirectory = Path.Combine(Path.GetTempPath(), $"loom-ao-builder-export-{Guid.NewGuid():N}");
        Directory.CreateDirectory(testDirectory);
        var workflowFile = Path.Combine(testDirectory, "workflow.json");
        var scriptFile = Path.Combine(testDirectory, "workflow-builder.cs");
        var scriptInputFile = Path.Combine(testDirectory, "script-input.json");
        var candidateFile = Path.Combine(testDirectory, "candidate.json");
        await File.WriteAllTextAsync(
            workflowFile,
            WorkflowJsonSerializer.Serialize(new WorkflowInstance
            {
                InstanceId = "workflow.ao-export",
                StartNodeId = "state.start",
                CurrentNodeId = "state.start",
                EndNodeId = "state.start",
                Status = WorkflowStatus.Drafting,
                ContractBinding = new ContractBinding
                {
                    Path = "assets/so-workflow/contract.json",
                    AssetRootPath = Path.Combine(FindRepositoryRoot(), "tests", "dotnet", "Techne.Loom.AgentOrchestrator.Tests", "Fixtures", "PromptReplanSkill"),
                },
                Context = new Dictionary<string, object?>(StringComparer.Ordinal)
                {
                    ["topic"] = "builder export test",
                },
                Nodes = new Dictionary<string, ITaskNode>(StringComparer.Ordinal)
                {
                    ["state.start"] = new StateNode
                    {
                        Id = "state.start",
                        Name = "Start",
                        Description = "Start state.",
                        WorkflowPhase = "phase.01",
                    },
                },
            }));

        try
        {
            var result = await RunCliAsync(
                $"--workflow-script --mode export --input-file \"{workflowFile}\" --output-file \"{scriptFile}\"");

            Assert.Equal(0, result.ExitCode);
            Assert.Contains("workflow.ao-export", result.StdOut, StringComparison.Ordinal);
            Assert.True(File.Exists(scriptFile));
            var script = await File.ReadAllTextAsync(scriptFile);
            Assert.Contains("namespace Techne.Loom.WorkflowScripts;", script, StringComparison.Ordinal);
            Assert.Contains("Edit(WorkflowInstance workflow, WorkflowScriptInput input)", script, StringComparison.Ordinal);
            Assert.DoesNotContain("WorkflowJsonSerializer", script, StringComparison.Ordinal);
            Assert.DoesNotContain("workflow.ao-export", script, StringComparison.Ordinal);

            await File.WriteAllTextAsync(scriptInputFile, "{\"runtimeBinding\":\"dotnet-ao\"}");
            var baseWorkflowJson = await File.ReadAllTextAsync(workflowFile);
            var editResult = await RunCliAsync(
                $"--workflow-script --mode edit --script-file \"{scriptFile}\" --input-file \"{scriptInputFile}\" --base-workflow-file \"{workflowFile}\" --output-file \"{candidateFile}\"");

            Assert.True(editResult.ExitCode == 0, editResult.StdOut + editResult.StdErr);
            Assert.True(File.Exists(candidateFile));
            Assert.Equal(baseWorkflowJson, await File.ReadAllTextAsync(workflowFile));
            var candidate = WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(candidateFile));
            Assert.Equal("workflow.ao-export", candidate.InstanceId);
            Assert.Equal("dotnet-ao", candidate.RuntimeBinding);
            Assert.False(string.IsNullOrWhiteSpace(candidate.RuntimeVersion));
        }
        finally
        {
            Directory.Delete(testDirectory, recursive: true);
        }
    }

    [Fact]
    public async Task ExportMode_RejectsOutputPathThatWouldOverwriteInput()
    {
        var testDirectory = Path.Combine(Path.GetTempPath(), $"loom-ao-builder-export-{Guid.NewGuid():N}");
        Directory.CreateDirectory(testDirectory);
        var workflowFile = Path.Combine(testDirectory, "workflow.json");
        var workflowJson = WorkflowJsonSerializer.Serialize(new WorkflowInstance
        {
            InstanceId = "workflow.ao-export-overwrite",
            StartNodeId = "state.start",
            CurrentNodeId = "state.start",
            Status = WorkflowStatus.Drafting,
        });
        await File.WriteAllTextAsync(workflowFile, workflowJson);

        try
        {
            var result = await RunCliAsync(
                $"--workflow-script --mode export --input-file \"{workflowFile}\" --output-file \"{workflowFile}\"");

            Assert.NotEqual(0, result.ExitCode);
            Assert.Equal(workflowJson, await File.ReadAllTextAsync(workflowFile));
        }
        finally
        {
            Directory.Delete(testDirectory, recursive: true);
        }
    }

    [Fact]
    public async Task EditMode_RequiresSkillPrefixForOwnedOutput()
    {
        var root = Directory.CreateTempSubdirectory("loom-ao-builder-skill-name-").FullName;
        try
        {
            var export = await RunCliAsync($"--schema-demo-output \"{root}\"");
            Assert.True(export.ExitCode == 0, export.StdOut + export.StdErr);
            var demo = Path.Combine(root, "workflow.demo.json");
            var script = Path.Combine(root, "edit.cs");
            var input = Path.Combine(root, "input.json");
            var invalid = Path.Combine(root, "candidate.json");
            var valid = Path.Combine(root, "sample-skill--candidate.json");
            await File.WriteAllTextAsync(script, "using Techne.Loom.Abstractions.TaskTracking.Model; namespace Techne.Loom.WorkflowScripts; public static class WorkflowInstanceBuilder { public static WorkflowInstance Edit(WorkflowInstance workflow, WorkflowScriptInput input) { workflow.OwnerSkillSlug = \"sample-skill\"; return workflow; } }");
            await File.WriteAllTextAsync(input, "{\"runtimeBinding\":\"dotnet-ao\"}");

            var rejected = await RunCliAsync($"--workflow-script --mode edit --script-file \"{script}\" --input-file \"{input}\" --base-workflow-file \"{demo}\" --output-file \"{invalid}\"");
            Assert.NotEqual(0, rejected.ExitCode);
            Assert.Contains("must begin with", rejected.StdOut + rejected.StdErr, StringComparison.Ordinal);
            Assert.False(File.Exists(invalid));

            var accepted = await RunCliAsync($"--workflow-script --mode edit --script-file \"{script}\" --input-file \"{input}\" --base-workflow-file \"{demo}\" --output-file \"{valid}\"");
            Assert.True(accepted.ExitCode == 0, accepted.StdOut + accepted.StdErr);
            Assert.Equal("sample-skill", WorkflowJsonSerializer.Deserialize(await File.ReadAllTextAsync(valid)).OwnerSkillSlug);
        }
        finally
        {
            Directory.Delete(root, recursive: true);
        }
    }

    private static async Task<(int ExitCode, string StdOut, string StdErr)> RunCliAsync(string arguments)
    {
        var assemblyPath = typeof(WorkflowBuilderExportCliTests).Assembly.Location;
        var cliPath = assemblyPath.Replace("Techne.Loom.AgentOrchestrator.Tests.dll", "ao.dll", StringComparison.Ordinal);
        var startInfo = new ProcessStartInfo
        {
            FileName = "dotnet",
            Arguments = $"\"{cliPath}\" {arguments}",
            WorkingDirectory = Path.GetTempPath(),
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        using var process = Process.Start(startInfo) ?? throw new InvalidOperationException("Failed to start AO CLI process.");
        var stdoutTask = process.StandardOutput.ReadToEndAsync();
        var stderrTask = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync();
        return (process.ExitCode, await stdoutTask, await stderrTask);
    }

    private static string FindRepositoryRoot()
    {
        var current = new DirectoryInfo(AppContext.BaseDirectory);
        while (current is not null)
        {
            if (File.Exists(Path.Combine(current.FullName, "Techne.Loom.sln")))
            {
                return current.FullName;
            }

            current = current.Parent;
        }

        throw new DirectoryNotFoundException("Repository root not found.");
    }
}
