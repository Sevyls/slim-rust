# AGENTS.md

A Rust port of Slim 4 (slimphp/Slim 4.x). Slim's behavior is the spec: when in doubt, do what Slim does.

## Layout
- `crates/slim`: core (routing in `src/routing/`, middleware in `src/middleware/`, errors in `src/error/`, PSR-7-like types in `src/http/`, PHP helpers in `src/php.rs`)
- `crates/slim-view`: Twig-View port on minijinja
- `crates/slim-cli`: `slim new`; it embeds `skeleton/` via `include_str!` (its `FILES` list must match the skeleton; a test enforces this)
- `skeleton/`: Slim-Skeleton port; its `AGENTS.md` and `.claude/skills/slim/SKILL.md` ship into every new app
- `docs/SPEC.md`: requirement IDs and deliberate deviations; `docs/PLAN.md`: architecture

## Rules
- Every behavior is a SPEC ID. New or changed behavior: update `docs/SPEC.md` and tag the test with `// SPEC: ID`.
- Deviations from Slim go in SPEC.md §Deviations, with a reason.
- Deliberate shortcuts are marked `// ponytail:` with the ceiling and the upgrade path.
- Keep the core lean: no new default features or dependencies without a reason.

## Checks (all must pass)
```bash
cargo test --workspace --all-features
cargo test -p slimframework --no-default-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
scripts/spec-coverage.sh
```
