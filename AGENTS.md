# AGENTS.md — mivio Autonomous Development Rules

1. **Read Before Editing**: Consult `DESIGN.md` for UI tokens/layout, `docs/architecture.md` for module/state contracts, `docs/testing-and-ci.md` for verification gates, and `docs/roadmap.md` for v1 Non-Goals.
2. **Engineering Principles**: Enforce SOLID (strict DIP toward `crates/core`), KISS, YAGNI (never add v1 Non-Goals or unused stubs), and conditional DRY (Rule of Three).
3. **Zero Code Comments**: Comments (`//`, `/* */`, `#`) are strictly forbidden in `crates/` and `tools/`. Put "Why" in commit messages (`Why:`) and `docs/adr/`. Run `python3 tools/check_no_comments.py` before every commit.
4. **No Floating-Point Time**: All PTS, `t`, `Δt`, `dt`, and VFR/DROP/DUP math must use `i128` integers.
5. **Single Theme Source**: Never hardcode `Color32` or magic spacing inside UI widgets; import tokens from `theme.rs`.
6. **Idle CPU 0%**: Never call `thread::sleep` in UI code or poll `request_repaint()` when idle; workers trigger a single `ctx.request_repaint()` after sending an event.
7. **Mechanical Verification Gate**: Every change must pass `check_no_comments.py`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
8. **Atomic Commits**: One logical change per commit, separating `refactor` from `feat`/`fix`, with a `Why:` line in the commit body.
9. **Zero-Trust Audits**: Before declaring completion, run independent specialist audits (Architecture/SOLID, Media/Measurement Red-Team, QA/CI/Docs) until zero defects remain.
