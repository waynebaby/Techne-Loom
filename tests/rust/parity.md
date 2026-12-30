# Behavioral parity regression inventory

`dotnet-parity.tsv` records the full xUnit display name, source, responsibility, executable Rust test names and checked behavior. The first inventory contains 1,022 cases from 859 methods. Parameterized rows keep the actual display values, including null and empty strings. A native test may loop over several cases. Inspect the assertions and data values when adding a row.

| Responsibility | Initial cases | Required evidence |
| --- | ---: | --- |
| native | 852 | Executed Rust assertions for the corresponding behavior |
| shared | 89 | Repository checks against the same files, documentation or release tooling |
| managed | 81 | .NET-specific behavior such as CLR types, Roslyn, the managed package layout and managed MCP client APIs |

The inventory measures scenario coverage. It does not measure source lines or branches. Native and managed host interfaces differ. For example Rust launches its own worker, uses private local storage and scoped browser authorization, and validates Lua against its catalog. The .NET entry assembly, machine capability API and Roslyn syntax remain under their original tests. Windows event-handle checks require Windows. Linux exercises the process, pipes and independent file handles.

## Reproduce on Linux

Use a fresh results directory. Capture the full test lists so a filtered run cannot count as complete.

```bash
set -euo pipefail
out="$(mktemp -d)"
(
  cd src/rust
  cargo +1.90.0 build --release --workspace --locked
  cargo +1.90.0 test --workspace --locked -- --format pretty | tee "$out/rust.log"
)
LD_LIBRARY_PATH="$PWD/src/rust/target/release:${LD_LIBRARY_PATH:-}" \
  dotnet test Techne.Loom.sln -c Release --logger trx --results-directory "$out/trx"
python3 scripts/CheckRustTestParity.py --trx "$out/trx" --rust-log "$out/rust.log"
```

The release jobs compare the managed run with the inventory. Rust Runtime CI checks the native log, runs paired apphost comparisons, then runs the additional tests that require both executables and generated fixtures. The isolated enhancement smoke uses synthetic role responses and real CLI, file, MCP and audit operations.

## Regression review

| Failure observed | Dedicated checks and neighboring boundaries |
| --- | --- |
| A later or conditional producer could satisfy an earlier output obligation | Unreachable sources, first iteration of a cycle, single branch producers and early joins |
| Invalid resume data could replace a projected value or hide a missing key | Empty named output, nested path, unrelated payload, plain legacy payload and unchanged disk state |
| Route or validation errors were missed on direct execution | Missing validation, gates or routes, read-only failure path and simultaneous file and catalog diagnostics |
| A secondary Ask could suppress the primary selection | Additional guidance with the primary step retained, duplicate wait, duplicate transition, foreign owner and unknown group |
| Recovery and operation replay could reuse invalid evidence | Mismatched wait, repeat operation, input conflict, malformed ledger and concurrent submissions |
| Stored drafts and receipt state could diverge | Restart, wrong owner, wrong correlation key, stale generation, attachment binding and read-only status |
| Runtime validation and reporting could disagree | Missing, null, false and wrong typed values, missing outputs, rejected delivery, replay and terminal status |
| Skill binding or attestation drift | Wrong Lua version, wrong contract or revision, stale generation ID, incomplete reviews and mismatched coverage counts |

Keep an explicit explanation for every exception. The validator rejects duplicate cases, unmapped rows, missing source methods, unresolved classifications, ambiguous test names and missing successful native results. A name match alone cannot validate the substance of a test.
