# Loom Rust candidate

Run `loom --version` to identify this build. Select `loom agent` for rust-ao or `loom skill` for rust-so. Use a separate directory for each implementation and version.

Pass `--workflow-script --mode build --script-file builder.lua --input-file input.json --output-file candidate.json`. Set scriptBinding.language to lua and languageVersion to 5.4 in the input. Define a local Build(input) returning a loom.object table. Preserve input.runtimeBinding and input.runtimeVersion. Use loom.array for lists and loom.null for explicit null. Edit uses local Edit(workflow,input) and an additional --base-workflow-file. Choose a new output path. Verify uses local Verify(actual,reference,model) and requires --verify-script, --reference-workflow-file and --verification-output-file. This preview requires an exact reference match.

Use compile, run, status or resume with --workflow-file. Resume takes --result-file with transition_id, wait_id copied from the pending entry and an object payload. Expressions use the loom.expression.lua contract version 1 and must return a boolean. Use a single writer per workflow.

The preview supports Lua expression steps, external waits and fan-out. Start an MCP server with loom agent mcp stdio or loom skill mcp stdio. Compile, run, resume and status tools operate on local files. Supply a unique operation_id for each mutation and reuse it only when retrying identical inputs. The CLI accepts --operation-id for run and resume. Use the matching .NET installation for C# workflows, Ask and existing .NET sessions. Cross-runtime recovery is unsupported.
