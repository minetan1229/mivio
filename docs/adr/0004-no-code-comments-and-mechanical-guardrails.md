# ADR-0004: Zero Code Comments with Lexer-Based Mechanical Enforcement

- **Status**: Accepted
- **Date**: 2026-12-15

## Context

Inline code comments rapidly diverge from evolving implementations and mislead both human readers and autonomous coding agents.

## Decision

All comments (`//`, `/* ... */`, including doc comments) are strictly banned in source files under `crates/` and `tools/`. Rationale ("Why") is recorded exclusively in commit messages (`Why:`) and `docs/adr/` or `docs/architecture.md`. Enforcement is automated via a lexer-aware checker (`tools/check_no_comments.py`) wired into CI.

## Consequences

- Identifiers, types, and module boundaries must remain self-explanatory (reinforcing KISS and SOLID).
- Lexer-aware parsing prevents false positives on URLs (`"https://..."`), raw strings (`r#"..."#`), and character literals (`'/'`).
