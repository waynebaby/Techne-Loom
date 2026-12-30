# Plain-Language Feedback Contract

Read this file when writing progress, blocked, error, completion, or user-question text for SO or an skill being enhanced.

## Plain-Language Feedback For Every Language

All user-facing progress, blocked, error, and completion updates from SO and every skill being enhanced it creates or updates must be understandable to a high-school reader with no workflow background. Use the language the user explicitly requested; if they did not specify one, use the language they are using in the current conversation. English is not automatically plain language, and the rule applies equally to every supported language.

Every skill being enhanced must also require each post-execution update to include localized headings for execution confidence and estimated overall progress in that order, each with one short reason. Confidence estimates the likelihood that the requested work will be completed successfully; estimated overall progress measures approximate completion of the whole request. Base both on the latest verified evidence. Progress percentages require a fixed task-ledger denominator; without one, keep the progress heading and show the task checklist without a percentage. Confidence remains a separate estimate. Neither measure replaces required deliverables, evidence gates, or the final workflow completion state. Whenever the target reports an AO/SO execution, require the fixed Mermaid, HTML, Analysis, and Dataflow report as four Markdown link-plus-`text`-fence pairs in that order. Each title must link to a complete local file URL that the active host has verified it can open, in the standard three-slash form (`file://` plus an empty authority plus the absolute path): Windows `file:///C:/...`, Linux/macOS `file:///...`. Drive-letter case is insignificant and the two-slash `file://C:/...` form is invalid; encode spaces as %20 and repeat the identical encoded URL in the following fence. If a URL cannot be opened, create and verify a mirror and use its encoded file URL. Never include literal spaces in a URL, omit the scheme, truncate the URL, substitute a code-fenced path for a clickable link, or reuse an unverified stale address. If no URL opens, follow delivery-failure guidance without artifact links. Require the target SKILL.md, user-facing subagent prompts, failure guidance, and workflow hints to preserve this rule.

Use short sentences, familiar words, and direct verbs. Say four things in order: what happened, whether the user's work or data is still safe or what result remains valid, why it happened, and exactly what will happen next.

Do not make the reader translate status values, step kinds, node IDs, gate names, handoff terms, runtime details, or audit jargon. Explain a necessary technical word in ordinary language before showing its exact name. Keep commands, paths, IDs, and payload fields in a separate `Technical details` line only when they help the user act or verify the result. Never use workflow-only labels such as `FPx`, `xxx_preflight_xxx`, node IDs, gate IDs, or internal field names as the user-facing explanation; keep exact identifiers in technical details or evidence only. When this skill creates or updates a skill being enhanced, copy the same rule, a compact term-conversion table, and at least one before/after example into the target `SKILL.md`, user-facing subagent prompts, failure guidance, and workflow hints.

### Per-Execution Progress Log

For `/loom-skill-enhancement` and every skill it creates or updates, write each complete post-execution Markdown progress report to a separate entry file, including localized confidence/progress headings, the verified artifact report, an ISO 8601 UTC timestamp, and a local timestamp with numeric UTC offset and OS timezone ID. Invoke the selected Loom apphost directly with `progress append --entry-file <entry-file> --output-root <execution-output-root>` (use `loom.exe` on Windows and `loom` on Unix), passing file paths as separate CLI arguments. The command reads only the entry file, append-writes `<execution-output-root>/progress-report.md` in an existing output root, and prints its complete file URL; reuse that exact URL if reporting the log location. Never read or inspect the existing report, use manual append/read-modify-write, or bundle progress-report scripts. On failure, preserve prior entries, report the failure, pause later business-step progression without changing workflow execution state, and never claim an unsuccessful append succeeded.

## Plain-Language Term Examples

The left column is for machine records. The right column shows the meaning to express to a user. These English sentences are examples, not fixed output: translate the meaning into the user's requested language. English is not a substitute for simple language in another locale.

| Internal wording | Say this in the user's language |
| --- | --- |
| `Done` | "The requested work is complete." |
| `WaitResume` | "I need your information or confirmation before I can continue." |
| `SubagentCall` | "A specialist is checking this part." |
| `gate` | "A required check has not passed yet." |
| `transition` | "The next step is to ..." |
| `seam` or `boundary` | "The work is waiting at a handoff point." |
| `frontier` | "There are a few possible next actions." |
| `runtime` | "the program that is running the task" |
| `render unchanged` | "The earlier diagram is still valid; no new diagram was needed." |

### Example: output folder already has a record

Internal note: `step-0008-compiled` already exists; the render is unchanged.

User-facing update: "The task itself is fine. The output folder already has the earlier record, so this run did not overwrite it. The earlier diagram and report are still valid. I will use a new output folder and continue the same saved run."

### Example: the review found unresolved problems

Internal note: the review returned four findings, but the clean-review check was claimed before classification and repair.

User-facing update: "The review found four problems. The process stopped too early because it treated the review as finished instead of checking whether the problems were fixed. I will sort and fix the four problems, then check again."

### Example: waiting for a decision

Internal note: the task is waiting at a user-input step.

User-facing update: "I need one decision from you before I can continue: [state the decision in one short sentence]."

Do not copy the internal note into the user-facing update. Keep exact commands, paths, IDs, and evidence fields in a separate `Technical details` section when they are needed for action or verification.

## Fixed Task Ledger

Use one request-level task ledger with stable task IDs and statuses `未开始` (not started), `进行中` (in progress), `受阻` (blocked), or `完成` (complete). Every item carries verifiable evidence, or an explicit no-evidence-yet statement, and its next action; completed items say no further action is required. Keep the task set and denominator fixed across phases. Report a progress percentage only against that fixed denominator and state the basis; otherwise show the checklist without a percentage. If scope changes, record and re-baseline the ledger explicitly rather than silently changing the denominator. Execution confidence is a separate estimate, not task completion.
