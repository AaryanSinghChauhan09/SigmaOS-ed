# AGENTS.md — SigmaOS-ed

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

- ed(1)-compatible line editor engine: POSIX ed command language —
  line addressing (`n`, `$`, `.`, `+n`, `-n`, `/re/`, `?re?`, `%`,
  `a,b` ranges), text commands (`a i c d p n l =`), file commands
  (`e E f r w`), `s` substitution, `m t k j z`, shell escape `!`,
  `u` undo with checkpoint/restore.
- `/re/` and `?re?` search uses the `regex` crate; commands execute
  against an in-memory line buffer with 1-based line numbers like
  upstream ed.

## Repository Skill

- Read `.agents/skills/sigmaos-ed-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
