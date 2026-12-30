# Install And Run

[中文](../../zh-cn/getting-started/install.md) | [Root](../README.md)

Stable ships eight .NET runtimes and one Abstractions SDK. Beta adds eight `Techne.Loom.Runtime.Rust.<rid>` packages at the same beta version. Beta auto-selection prefers Rust. New `/loom-skill-enhancement` beta sessions require Rust and Lua 5.4 throughout. Keep existing sessions on their original implementation and version.

## Run a published package

Select the exact version, implementation and RID from the [beta](../../../packages.beta.md) or [stable](../../../packages.released.md) index. Follow [platform and checksum verification](../reference/runtime/platform-detection.md). The extracted apphost is self-contained. Run the following in its `tools/<rid>` directory. On Windows replace `./loom` with `.\loom.exe`.

```sh
./loom --guide
./loom --no-compat-hint --version
./loom --no-compat-hint --capabilities
./loom skill ls .
```

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

The last command lists the current directory and writes progress and result frames. Read the last `<so_property>` block for the result. For a previous package without the global switch, use the environment variable instead.

## Build from source

For development use Git, .NET SDK 9 and Rust 1.90. See [contributing](../../../CONTRIBUTING.md) and the [Rust tests](../../../tests/rust/parity.md) for the native Lua library and test commands.
