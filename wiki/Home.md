# SigmaOS-pkg-config

pkg-config-compatible .pc file query tool (--cflags/--libs/--modversion/--exists)

**Status:** Implemented · stability `stable` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `pkg-config`, `sigmaos-pkg-config`
- **Depends on:** none declared
- **Test evidence:** `9 integration tests; 87/88 differential cases byte-identical vs Debian pkg-config 1.8.1 (real .pc corpus + synthetic Requires.private/--static matrix)`
- **Next milestone:** pkgconf edge cases (personality, strip, define-prefix); exotic multi-root lib ordering

## Overview

pkg-config-compatible .pc file query tool (--cflags/--libs/--modversion/--exists)

- **Category:** System Utilities
- **Engine:** pkg-config
- **Tier:** 2
- **Language:** Rust
- **Provides:** `pkg-config`

Part of the [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS)
multi-repository component ecosystem.

## Build & Test

```sh
cargo build
cargo test
```

## Contract

This component declares its interface in `COMPONENT.toml`:

- `provides` — capabilities other components may depend on
- `depends_on` — component names this component requires

## License

GPL-3.0-or-later — see [LICENSE](../LICENSE).

## What's next

- Declared next milestone: pkgconf edge cases (personality, strip, define-prefix); exotic multi-root lib ordering
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-meta](https://github.com/AaryanSinghChauhan09/SigmaOS-meta) — fleet status & agent guide
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-pkg-config)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
