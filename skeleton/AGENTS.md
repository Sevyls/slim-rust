# AGENTS.md

A slim app: a Rust port of the Slim 4 PHP micro-framework, laid out like
Slim-Skeleton. Read `.claude/skills/slim/SKILL.md` before changing anything.

## Commands
- `cargo run`: serve on `127.0.0.1:8080` (`APP_ADDR` overrides; see `src/app/settings.rs` for env vars)
- `cargo test`: tests call `create_app(Settings::default()).handle(Request::get("/"))`, no network
- `cargo clippy --all-targets -- -D warnings`

## Where things go
| What | File |
|---|---|
| Routes | `src/app/routes.rs` |
| App-wide middleware | `src/app/middleware.rs` |
| Container bindings (repositories, services) | `src/app/repositories.rs`, `src/app/dependencies.rs` |
| Settings (env) | `src/app/settings.rs` |
| Actions (one struct per endpoint) | `src/application/actions/<domain>.rs` |
| JSON error handler | `src/application/handlers.rs` |
| Domain models, repository traits, domain errors | `src/domain/<domain>.rs` |
| Repository implementations | `src/infrastructure/persistence.rs` |
| Tests | `tests/` |
