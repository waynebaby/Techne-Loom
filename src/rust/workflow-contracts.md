# Rust workflow contracts

Use the [Lua builder and editor](workflow-builder.lua) with an external input JSON file. Set `scriptBinding` to `{"language":"lua","languageVersion":"5.4","contractId":"loom.workflow-script","contractVersion":"1"}`. A build also takes `graph` and an optional fresh `instance`. Edit takes an unstarted base workflow and an optional `description`. Each output must be a new path.

The graph declares the initial state, terminal state, nodes, context and a Lua expression binding. The apphost supplies the exact runtime version and `rust-ao` or `rust-so` binding. Never carry a history, a pending wait, or a replay ledger into a new instance.

## External results

Use the named transition and the wait ID from its current pending entry. The workflow owns the wait. Submit a separate result file such as `{"transition_id":"review","wait_id":"<current wait>","payload":{"answer":"accepted"}}`. A successful payload admission can still fail the branch predicate. A blocked response may therefore identify the same pending work.

## Consumer responses

The [runtime guide](../loom-guide.md) describes the command envelopes. Resolve the workflow and event paths from that response. Use the contract's declared fields and the selected transition's projection. Preserve the distinction between an absent property, null, false, an empty array and an empty object. Keep Ask pairing links out of application logs.
