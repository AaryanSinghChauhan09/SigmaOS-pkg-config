# AGENTS.md — SigmaOS-pkg-config

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code (`#![forbid(unsafe_code)]`).
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only.
- Single `main` branch; tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.

## Component notes

- pkg-config-compatible `.pc` parser/resolver: `Name:`/`Version:` fields,
  `key=value` variables, `${var}`/`${pcfiledir}` expansion, `Requires` /
  `Requires.private` recursion (comma and whitespace separated, version
  constraints `= != < <= > >=`), `--cflags/--libs/--static/--modversion/
  --exists/--variable/--atleast-version/--exact-version/--print-requires`.
- Search path: `PKG_CONFIG_PATH`, `PKG_CONFIG_LIBDIR`, then compiled-in
  defaults; `*`/`?` glob expansion in path components.
- System default dirs (`/usr/include`, `/usr/lib`, ...) filtered from
  output like upstream pkg-config.

## Repository Skill

- Read `.agents/skills/sigmaos-pkg-config-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
