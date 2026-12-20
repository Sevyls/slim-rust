# Contributing to slim-rust

This page covers repository contributions, not application development. For
building an app, start with [Getting started](GUIDE.md).

## Before changing behavior

Read the repository [AGENTS.md](../AGENTS.md), then consult
[PLAN.md](PLAN.md) for architecture and [SPEC.md](SPEC.md) for the current
behavioral contract. Every behavior is represented by a SPEC ID and tested
with a `// SPEC: ID` marker. When behavior changes, update the specification,
its test and the user documentation together. Put deliberate deviations from
PHP Slim in the deviations section of SPEC.

The port should follow Slim's behavior where applicable, but must not pretend
that a PHP-only feature exists in Rust. Keep the core lean; optional features
should be justified and documented. Mark deliberate implementation ceilings
and their upgrade path with the repository's `// ponytail:` convention.

## Repository layout

| Area | Location |
|---|---|
| Core framework | `crates/slim/` |
| MiniJinja view integration | `crates/slim-view/` |
| `slim new` generator | `crates/slim-cli/` |
| Generated application | `skeleton/` |
| Behavioral specification | `docs/SPEC.md` |
| Architecture and port decisions | `docs/PLAN.md` |

The CLI embeds a packaged snapshot of `skeleton/` from
`crates/slim-cli/skeleton/`; the snapshot's `Cargo.toml.template` corresponds
to `skeleton/Cargo.toml`. Update both copies together. A test checks the file
list and contents against the source skeleton.

## Validation

Run the repository checks before proposing a change:

```bash
cargo test --workspace --all-features
cargo test -p slimframework --no-default-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
scripts/spec-coverage.sh
```

Add focused tests for new or changed behavior. Keep examples compilable where
possible, and update the documentation chapter that describes the affected API.

## Publishing crates

Pull requests and pushes to `main` run the
[crates.io workflow](../.github/workflows/publish-crate.yml), including the
repository checks and `cargo publish --dry-run` for each crate. Publishing does not run for
ordinary pushes or tags.

To publish a crate, create a GitHub Release tagged `<package>-v<version>`, for
example `slim-view-v0.1.1`. Supported packages are `slimframework`, `slim-view`
and `slim-cli`. The tag must match the selected package's Cargo version. The
release triggers the same verification pipeline; only after it succeeds does a
separate job publish that one package using the Actions secret `CRATES_IO_TOKEN`.
Give the secret only the `publish-new` and `publish-update` scopes. Publish
`slimframework` before versions of `slim-view` or `slim-cli` that depend on it.
Publishing crate versions is generally permanent, so review the package and
version before publishing.

## PHP Slim references

The upstream [Slim 4 documentation](https://www.slimframework.com/docs/v4/)
is a behavioral reference for the port. Translate concepts to the actual Rust
API and clearly label differences rather than copying PHP snippets into Rust
docs. The upstream contributor branch and style rules do not govern this
repository; follow its current GitHub contribution process and the
repository-specific instructions above.
