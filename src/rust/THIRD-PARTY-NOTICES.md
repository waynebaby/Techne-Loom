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
| `adler2` 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| `adler32furious` 0.1.2 | MIT OR Apache-2.0 |
| `arbitrary` 1.5.0 | MIT OR Apache-2.0 |
| `autocfg` 1.5.2 | Apache-2.0 OR MIT |
| `base64` 0.23.1 | MIT OR Apache-2.0 |
| `bitflags` 2.13.2 | MIT OR Apache-2.0 |
| `bstr` 1.14.0 | MIT OR Apache-2.0 |
| `bytes` 1.12.2 | MIT |
| `cc` 1.16.0 | MIT OR Apache-2.0 |
| `cfg-if` 1.0.5 | MIT OR Apache-2.0 |
| `core_detect` 1.0.0 | MIT/Apache-2.0 |
| `crc32fast` 1.5.6 | MIT OR Apache-2.0 |
| `derive_arbitrary` 1.5.0 | MIT OR Apache-2.0 |
| `either` 1.19.0 | MIT OR Apache-2.0 |
| `encoding_rs` 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| `equivalent` 1.0.3 | Apache-2.0 OR MIT |
| `find-msvc-tools` 0.1.18 | MIT OR Apache-2.0 |
| `flate2` 1.2.0 | MIT OR Apache-2.0 |
| `getrandom` 0.2.17 | MIT OR Apache-2.0 |
| `hashbrown` 0.17.2 | MIT OR Apache-2.0 |
| `http` 1.6.0 | MIT OR Apache-2.0 |
| `httparse` 1.10.1 | MIT OR Apache-2.0 |
| `indexmap` 2.15.0 | Apache-2.0 OR MIT |
| `itoa` 1.0.19 | MIT OR Apache-2.0 |
| `libc` 0.2.192 | MIT OR Apache-2.0 |
| `lock_api` 0.4.14 | MIT OR Apache-2.0 |
| `log` 0.4.35 | MIT OR Apache-2.0 |
| `lua-src` 551.1.1 | MIT |
| `luajit-src` 210.7.5+63c8f1a | MIT |
| `maybe-dangling` 0.1.2 | Zlib OR MIT OR Apache-2.0 |
| `memchr` 2.8.4 | Unlicense OR MIT |
| `miniz_oxide` 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| `mlua-sys` 0.14.0 | MIT |
| `mlua` 0.12.3 | MIT |
| `multiversion_no_op` 1.0.0 | Apache-2.0 OR MIT |
| `num-traits` 0.2.19 | MIT OR Apache-2.0 |
| `once_cell` 1.21.4 | MIT OR Apache-2.0 |
| `parking_lot_core` 0.9.12 | MIT OR Apache-2.0 |
| `parking_lot` 0.12.5 | MIT OR Apache-2.0 |
| `percent-encoding` 2.3.2 | MIT OR Apache-2.0 |
| `pkg-config` 0.3.34 | MIT OR Apache-2.0 |
| `proc-macro2` 1.0.113 | MIT OR Apache-2.0 |
| `quote` 1.0.47 | MIT OR Apache-2.0 |
| `redox_syscall` 0.5.18 | MIT |
| `ring` 0.17.14 | Apache-2.0 AND ISC |
| `roxmltree` 0.20.0 | MIT OR Apache-2.0 |
| `rustc-hash` 2.1.5 | Apache-2.0 OR MIT |
| `rustls-pki-types` 1.16.0 | MIT OR Apache-2.0 |
| `rustls-webpki` 0.103.17 | ISC |
| `rustls` 0.23.49 | Apache-2.0 OR ISC OR MIT |
| `rustversion` 1.0.23 | MIT OR Apache-2.0 |
| `scopeguard` 1.2.0 | MIT OR Apache-2.0 |
| `serde_core` 1.0.230 | MIT OR Apache-2.0 |
| `serde_derive` 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` 1.0.157 | MIT OR Apache-2.0 |
| `serde` 1.0.230 | MIT OR Apache-2.0 |
| `shlex` 2.0.1 | MIT OR Apache-2.0 |
| `simd-adler32` 0.3.10 | MIT |
| `simdutf8` 0.1.5 | MIT OR Apache-2.0 |
| `sirocco` 0.4.3 | MIT OR Apache-2.0 |
| `smallvec` 1.16.7 | MIT OR Apache-2.0 |
| `subtle` 2.6.1 | BSD-3-Clause |
| `syn` 3.0.12 | MIT OR Apache-2.0 |
| `unicode-ident` 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `untrusted` 0.9.0 | ISC |
| `ureq-proto` 0.7.3 | MIT OR Apache-2.0 |
| `ureq` 3.6.1 | MIT OR Apache-2.0 |
| `utf8-zero` 0.8.1 | MIT OR Apache-2.0 |
| `wasi` 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| `webpki-roots` 1.0.12 | CDLA-Permissive-2.0 |
| `which` 8.0.7 | MIT |
| `windows-link` 0.2.1 | MIT OR Apache-2.0 |
| `windows-sys` 0.52.0 | MIT OR Apache-2.0 |
| `windows-targets` 0.52.6 | MIT OR Apache-2.0 |
| `windows_aarch64_gnullvm` 0.52.6 | MIT OR Apache-2.0 |
| `windows_aarch64_msvc` 0.52.6 | MIT OR Apache-2.0 |
| `windows_i686_gnu` 0.52.6 | MIT OR Apache-2.0 |
| `windows_i686_gnullvm` 0.52.6 | MIT OR Apache-2.0 |
| `windows_i686_msvc` 0.52.6 | MIT OR Apache-2.0 |
| `windows_x86_64_gnu` 0.52.6 | MIT OR Apache-2.0 |
| `windows_x86_64_gnullvm` 0.52.6 | MIT OR Apache-2.0 |
| `windows_x86_64_msvc` 0.52.6 | MIT OR Apache-2.0 |
| `zeroize` 1.9.2 | Apache-2.0 OR MIT |
| `zip` 4.6.1 | MIT |
| `zlib-rs` 0.6.10 | Zlib |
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
