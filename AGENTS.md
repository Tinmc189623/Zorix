# Working on Zorix

Zorix is an experimental systems language for AI agents. Its Rust compiler and verification pipeline are research prototypes; describe implemented behavior and limitations accurately.

## Project map

- `src/language/` contains the AST, lexer, parser, type checker, and Rust code generator; `src/ownership.rs` checks the current restricted array ownership model.
- `src/verify.rs` and `src/verify/native.rs` implement the Z3 and restricted native verification backends. `src/compiler.rs` builds and runs executables; `src/contract.rs`, `src/diagnostics.rs`, `src/cli.rs`, and `src/main.rs` handle baselines, JSON results, and the CLI.
- `tests/end_to_end.rs` exercises the CLI. `examples/` contains programs and their accepted contract baselines. `docs/` describes the language, ownership, architecture, and roadmap.
- `site/` is the static English GitHub Pages site; `.github/workflows/pages.yml` publishes only that directory.

## Engineering principles

- Preserve fail-closed verification and the explicit experimental escape hatch. Do not label unknown, unsupported, timed-out, or failed checks as verified.
- Keep source semantics, verification conditions, ownership checking, and generated code consistent. Update the relevant specifications and examples when behavior changes.
- Add positive and negative regression coverage for semantic, ownership, or verification changes, including safety and trust-boundary failures where relevant.
- The native verifier currently covers only parameter-free deterministic programs without helper functions. Helper calls are limited to earlier pure scalar functions; contracts cannot call functions. Array writes are restricted to unborrowed owners or exclusive borrows, and `repeat` has a fixed count. Neither backend proves the compiler or machine code correct. Avoid overstating capabilities or parity with other languages.
- Keep contract baseline compatibility unless a deliberate, documented migration is required. Preserve third-party notices and the actual MITNC-1.0 license; it is not standard MIT.
- Respect existing user changes. Never commit credentials, private data, local tools, caches, generated binaries, or unrelated files. Inspect the staged file list before committing.

## Verification

For Rust changes, run `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` when the toolchain and Z3 are available. Set `ZORIX_Z3` to the Z3 executable if necessary. Report unavailable checks and platform limitations honestly.

For website changes, check the English copy against the current implementation, test links and keyboard focus, and inspect desktop and mobile layouts. The site must work as static files under the `/Zorix/` base path without a build step. Review accessibility, reduced-motion behavior, and horizontal overflow.

Git uses SHA-256 objects in this repository. Preserve the SHA-256-aware checkout used by CI and the Pages workflow.
