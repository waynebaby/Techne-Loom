# Changelog

[中文](CHANGELOG.zh-CN.md)

## What’s New

Check the [beta](packages.beta.md) or [stable](packages.released.md) index for the exact released version. Changes below describe the development branch. Older packages keep their own output contract.

### CLI compatibility

- The first stdout line gives the required Skills + Designer version and the catalog for updating the whole skill. It comes from the same build as `loom --version`.
- To parse JSON, frames or URLs, run `loom --no-compat-hint --guide` or set `LOOM_NO_COMPAT_HINT=1` for the child process. The environment setting works across old and new builds. MCP stdio and internal Ask workers remain protocol-only.
- Package checks compare the hint, identity, capabilities and bundled guide against the release version.

### Rust on both channels

For cross-skill enhancement, `--skill-root` is the installed `loom-skill-enhancement` directory. Set `target_skill_path` in the context file to the absolute directory of the other skill containing `SKILL.md`. Omit the field only for self-enhancement. Use an external workflow path outside both directories. Update the entire enhancing skill and use the matching runtime for new sessions.

Cross-skill runs use `target_skill_enhancement`. The enhancer owns the reviewer instructions and the active session. Designer reads the target’s template and catalog, then returns a separate target-owned candidate for compilation. Keep `workflow_file`, `workflow_runtime_copy_json` and the event log tied to the original enhancement run. Completing this run does not authorize execution of the target’s business workflow.

All new sessions on both channels use Rust and Lua 5.4 throughout. Existing sessions keep their original apphost. The compiler checks missing producers and producers present on only one branch. See the [runtime guide](docs/en/guides/rust-native-runtime-guide.md) and the [case study](docs/en/articles/skill-unchanged-rules-gated.md) for the distinction between compile and execution evidence.

### Earlier changes

- Fixed Windows local artifact URLs to use the standard three-slash `file:///C:/...` form instead of the invalid two-slash `file://C:/...` form, which placed the drive letter in the URL authority and could not be opened by hosts. Linux/macOS URLs were already standard-compliant and are unchanged.
- Added flagship bilingual landing pages in `README.md` and `README.zh-CN.md`.
- Started the public documentation tree and authored AO/SO guide source documents.
