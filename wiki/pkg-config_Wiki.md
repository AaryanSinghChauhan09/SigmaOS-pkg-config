# SigmaOS-pkg-config Component Wiki

pkg-config-compatible .pc file query tool (--cflags/--libs/--modversion/--exists)

## Overview

SigmaOS-pkg-config is a SigmaOS component. **Language:** rust · **Tier:** 2 · **Stability:** stable

**Provides:** `pkg-config`

**Depends on:** (none)

**License:** GPL-3.0-or-later · **Maturity:** Implemented

**Test evidence:** 9 integration tests; 87/88 differential cases byte-identical vs Debian pkg-config 1.8.1 (real .pc corpus + synthetic Requires.private/--static matrix)

## Engineering principles

SigmaOS components follow fleet-wide rules: single responsibility,
fail-fast errors, secure defaults, SOLID/GRASP, DRY/KISS/YAGNI,
AAA + FIRST testing, SigmaOS identity only, GPL-3.0-or-later, and
`#![forbid(unsafe_code)]` outside kernel/driver modules.

## Development & verification

Run the build/test/lint gates before committing:

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

See `AGENTS.md` and `COMPONENT.toml` for the full contract and agent rules.

## Roadmap

**Next milestone:** pkgconf edge cases (personality, strip, define-prefix); exotic multi-root lib ordering

## See Also

- [Home](Home.md)
- [SigmaOS connector](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet registry and hub

---

*This page summarizes registry metadata; implementation details are established from the component repository's source, CI, and release evidence.*
