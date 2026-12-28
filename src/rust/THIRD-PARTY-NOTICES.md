# Rust Prototype Third-Party Notices

This notice describes the exact locked Rust prototype graph in `Cargo.lock`.
It covers runtime, build, and target-conditional packages in that lock; it is
not a per-artifact SBOM and does not establish release approval. The resolved
crate manifests and their packaged license files are the source for each
SPDX expression below. `cargo fetch --locked` was used to inspect the complete
locked package set, including packages not compiled for Linux x64.

## Locked Rust package inventory

| Package and version | Declared license |
|---|---|
| `autocfg` 1.5.2 | Apache-2.0 OR MIT |
| `bitflags` 2.13.2 | MIT OR Apache-2.0 |
| `bstr` 1.14.0 | MIT OR Apache-2.0 |
| `cc` 1.16.0 | MIT OR Apache-2.0 |
| `cfg-if` 1.0.5 | MIT OR Apache-2.0 |
| `either` 1.19.0 | MIT OR Apache-2.0 |
| `find-msvc-tools` 0.1.18 | MIT OR Apache-2.0 |
| `itoa` 1.0.19 | MIT OR Apache-2.0 |
| `libc` 0.2.192 | MIT OR Apache-2.0 |
| `lock_api` 0.4.14 | MIT OR Apache-2.0 |
| `lua-src` 551.1.1 | MIT |
| `luajit-src` 210.7.5+63c8f1a | MIT |
| `maybe-dangling` 0.1.2 | Zlib OR MIT OR Apache-2.0 |
| `memchr` 2.8.4 | Unlicense OR MIT |
| `mlua` 0.12.3 | MIT |
| `mlua-sys` 0.14.0 | MIT |
| `num-traits` 0.2.19 | MIT OR Apache-2.0 |
| `parking_lot` 0.12.5 | MIT OR Apache-2.0 |
| `parking_lot_core` 0.9.12 | MIT OR Apache-2.0 |
| `pkg-config` 0.3.34 | MIT OR Apache-2.0 |
| `proc-macro2` 1.0.113 | MIT OR Apache-2.0 |
| `quote` 1.0.47 | MIT OR Apache-2.0 |
| `redox_syscall` 0.5.18 | MIT |
| `rustc-hash` 2.1.5 | Apache-2.0 OR MIT |
| `scopeguard` 1.2.0 | MIT OR Apache-2.0 |
| `serde` 1.0.230 | MIT OR Apache-2.0 |
| `serde_core` 1.0.230 | MIT OR Apache-2.0 |
| `serde_derive` 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` 1.0.157 | MIT OR Apache-2.0 |
| `shlex` 2.0.1 | MIT OR Apache-2.0 |
| `smallvec` 1.16.7 | MIT OR Apache-2.0 |
| `syn` 3.0.12 | MIT OR Apache-2.0 |
| `unicode-ident` 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `which` 8.0.7 | MIT |
| `windows-link` 0.2.1 | MIT OR Apache-2.0 |
| `zmij` 1.0.23 | MIT |

## Vendored Lua attribution

The prototype links PUC-Rio Lua 5.4.9 through `lua-src` 551.1.1. The linked
runtime reports `_VERSION == "Lua 5.4"`. PUC-Rio requires the following credit
in the product or its documentation:

> Lua is licensed under the MIT license. Copyright © 1994–2017 Lua.org,
> PUC-Rio.

The Lua source license text is:

```text
Copyright © 1994–2017 Lua.org, PUC-Rio.

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do
so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The full `lua-src` wrapper license also appears in that crate's package
`LICENSE` file. The package's source checksum is recorded in `Cargo.lock`.

`mlua-sys`'s `vendored` feature places both `lua-src` and `luajit-src` in the
build dependency graph. Its vendored build selects LuaJIT only when the
separate `luajit` feature is enabled; the prototype enables `lua54` and checks
the linked interpreter version. `luajit-src` remains in the complete lock and
license inventory as a build dependency, but is not the linked interpreter.

## Distribution status

The repository root `LICENSE` remains the canonical license for Techne Loom.
The bilingual policy pages are [English](../../docs/en/governance/policies/license.md)
and [简体中文](../../docs/zh-cn/governance/policies/license.md).
[Third-party license texts](THIRD-PARTY-LICENSES.txt) cover the locked Cargo
registry packages, including build-only and target-specific dependencies.
The Rust package SPDX file records the pinned graph and identifies its exact
apphost by checksum. It does not identify all .NET runtime components. Before a runtime
package is distributed, generate an artifact-specific SBOM, include all
required upstream license and notice texts from this exact graph, and validate
the package contents. This prototype notice is not a substitute for that R08
release gate.
