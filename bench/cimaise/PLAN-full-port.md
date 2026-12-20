# Cimaise Rust port: full-port program (deferred)

> **Deferred.** This is the work program for a complete, production-grade port.
> The active, benchmark-scoped plan is [PLAN.md](PLAN.md). Nothing here is
> required for the benchmark; it stays as the reference for a later full port.

## Status and scope

**Status: planning only; not yet ready to implement.** The reference is
`bench/cimaise/php` at `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd`;
the target is the separate GPL-3.0-only workspace `bench/cimaise/rust`.
Slim core remains MIT. The PHP app is the behavior oracle, subject to the
explicit scope exception below. Documentation and code documentation are in
English. Do not expose the incomplete target to untrusted traffic.

The user has superseded the earlier unchanged-PHP-plugin requirement: port
the five **bundled** plugins to Rust. External plugin installation, arbitrary
third-party plugins, a public native-plugin API, unchanged PHP plugins and a
PHP bridge are **out of scope for now**. Preserve bundled-plugin lifecycle,
settings, state, UI and behavior, including the admin controls needed to use
them. Do not silently claim external-plugin compatibility. Plugin package
signing/key generation and third-party package installation are deferred with
that external-plugin system; record this exclusion wherever completeness or
command coverage is reported. The PHP reference remains necessary for tests
and benchmarks, not as a production plugin runtime.

The current target implements five HTTP endpoints and has partial parity
evidence; it is not a full app. Static discovery found 273 route declarations
(138 GET, 134 POST, 1 PUT; two paths are settings-dependent), plus 23
registered CLI command classes, a standalone installer, a worker, PWA assets,
and dynamic bundled-plugin behavior. These are discovery counts, **not**
proof of complete behavior. See [route-inventory.csv](route-inventory.csv);
handler hints are candidates, not verified contracts. The 25 task source files
include two classes not registered by `bin/console`; classify them before
claiming the entrypoint inventory is complete.

**Hard pre-implementation gate G0:** finish Phase 0 for *all* in-scope
entrypoints, shared behavior, data and bundled plugins; resolve missing design
artifacts and verify traceability before implementing further app behavior.
Current analysis has not frozen all handler branches, outputs, transactions,
configurations or SQLite/MySQL DDL. This plan is a complete **work program**,
not a claim that the source analysis or detailed design has already passed G0.
If G0 uncovers missing scope, add it to the inventory, requirements and tasks
before proceeding. Existing partial Rust work stays intact.

## Technical context and constraints

- Server-rendered PHP 8.2+ app with Twig, Slim 4, SQL/PDO, files, CLI and
  image jobs; the supported reference environment must match its lockfile.
  Prior parity used PHP 8.5.13; system PHP 8.6 was outside the locked Slim
  support declaration.
- Rust 2024, Tokio, slim-rust and SQLx SQLite are already used; select and
  justify additional dependencies only when required. Reuse existing core
  routing/middleware and rendering capabilities instead of building another
  framework. Do not widen default core dependencies or features gratuitously.
- Preserve existing SQLite and MySQL installations, 50 discovered tables per
  schema, migration history, user files and settings. Equal table names do
  not establish equal columns, constraints, indexes, or transaction semantics.
- Every introduced/changed behavior requires a `docs/SPEC.md` ID and focused
  test tagged `// SPEC: ID`; document deliberate Slim deviations there.
  Deliberate shortcuts use `// ponytail:` with ceiling and upgrade path.
  This project's user-approved external-plugin exclusion must be called out
  explicitly in Cimaise documentation and coverage reports.
- No applicable PHP-to-Rust transformation guideline was found in the
  available guideline collection. Source behavior, not a generic rewrite
  pattern, governs decisions. No separate project constitution was found;
  repository `AGENTS.md` is authoritative.

## Requirements and traceability

These are the plan's in-scope requirements; IDs 017–020, 024, 025 and 029
reflect the latest bundled-only plugin decision. Each row points to the
plan items and evidence expected when completed, **not existing evidence**.

| Requirement | Outcome | Plan items | Completion evidence |
|---|---|---|---|
| REQ-001 | In-scope static and dynamic HTTP entrypoints, methods and routing | 0.1, 3.1, 4.1, 5.2, 6.1 | Route inventory, handler cases |
| REQ-002 | Public browsing, filtering, search, navigation | 0.1, 3.1, 3.2 | Public-flow parity |
| REQ-003 | Publication, visibility, password, NSFW, metadata rules | 0.1, 2.2, 3.1, 5.2 | Cross-reader visibility matrix |
| REQ-004 | Album grants, revocation and media access controls | 0.1, 2.2, 5.2 | Auth/session/media tests |
| REQ-005 | Media/download bytes, headers, offload, failures | 0.1, 5.2 | Filesystem and HTTP parity |
| REQ-006 | Feeds, sitemap, robots and SEO | 0.1, 3.2, 7.1 | Feed and SEO comparisons |
| REQ-007 | Manifest, service worker, offline and PWA state | 0.1, 3.2 | Browser/PWA and state tests |
| REQ-008 | Authenticated admin content/settings CRUD | 0.1, 4.1, 4.2 | DB/file diffs, browser journeys |
| REQ-009 | Admin auth, remember, revocation, logout and CSRF | 0.1, 2.2, 4.1 | Security matrix |
| REQ-010 | Analytics, diagnostics, cache, logs, admin commands and update views | 0.1, 4.2, 6.2, 7.1 | Admin/CLI and side-effect tests |
| REQ-011 | Installer and installation lock on both databases | 0.1, 2.1, 7.2 | Isolated install/reinstall tests |
| REQ-012 | Update, maintenance, recovery and data preservation | 0.1, 7.2 | Update failure/recovery tests |
| REQ-013 | SQLite/MySQL existing data, schemas and migrations | 0.2, 2.1 | DDL/migration and round-trip matrix |
| REQ-014 | Registered CLI/worker commands except deferred external-plugin signing tools | 0.1, 5.1, 7.1 | CLI input/output/exit/state cases |
| REQ-015 | Durable concurrent image queue, retries and worker outcomes | 0.1, 5.1 | Queue failure/concurrency tests |
| REQ-016 | Image input, EXIF, variants, storage and engine failures | 0.1, 5.1, 5.2 | Image corpus and state diffs |
| REQ-017 | Port all five bundled plugins as Rust-owned functionality | 0.1, 6.1, 6.2 | Five plugin behavior matrices |
| REQ-018 | Bundled plugin lifecycle, settings and persisted state | 0.1, 6.1, 6.2 | Existing-site plugin migration tests |
| REQ-019 | Observable ordering and error semantics needed by bundled plugins | 0.1, 6.1, 6.2 | Hook/interaction cases |
| REQ-020 | Demo plugin request interception and security semantics | 0.1, 6.1 | Demo seed authorization cases |
| REQ-021 | Session, proxy, CSRF, rate limits, cache, errors and headers | 0.1, 2.2, 2.3 | Middleware and security matrix |
| REQ-022 | Filesystem paths, caches, logs, markers, bundled assets and streaming | 0.1, 2.1, 5.2, 7.2 | Isolated file-state comparisons |
| REQ-023 | Transaction boundaries and external side effects | 0.1, 0.2, 2.1, 5.1 | Rollback/concurrency/failure tests |
| REQ-024 | GPL app / MIT core boundary and explicit external-plugin exclusion | 0.3, 8.1 | Licenses, scope/deviation review |
| REQ-025 | Isolated parity per in-scope entrypoint and critical branch | 0.1, 1.1, 8.1 | Per-entrypoint results and safe fixtures |
| REQ-026 | Fair, reproducible benchmarks after relevant parity | 8.1, 8.2 | Raw results, configuration and write-up |
| REQ-027 | Languages, translations, editable text and bundled extensions | 0.1, 3.2, 4.2, 6.2 | Locale/browser and cache tests |
| REQ-028 | Contact, mail, CAPTCHA, GeoIP and provider failures | 0.1, 3.2, 7.1 | Local provider contract tests |
| REQ-029 | External plugin package/signature functionality explicitly deferred, not falsely reported supported | 0.3, 6.1, 8.1 | Documented exclusion and coverage report |
| REQ-030 | Classify unregistered `compat:smoke` and `lensfun:update` task classes | 0.1, 7.1 | Source/reachability evidence |

## Implementation steps and tasks

Task paths under `bench/cimaise/rust/src/` describe intended ownership, not
permission to create an abstraction before it is justified. For each phase,
consume the frozen contracts created in Phase 0. Each implementation task
must run its focused module tests, record pass/fail/skip counts, and add or
update the relevant SPEC ID and tagged tests. A failure is not completion.
Tasks within a phase may be split further after G0; do not start a later phase
until its dependencies and gates pass.

### Phase 0 — Complete analysis and design (G0)

**0.1** Characterize every reachable entrypoint and bundled feature;
requirements REQ-001–012, REQ-014–023, REQ-025, REQ-027, REQ-028, REQ-030.
**0.2** Freeze storage and side-effect contracts; REQ-013, REQ-023.
**0.3** Resolve target design, license and exclusions; REQ-024, REQ-029.

- [ ] T001 [Plan:0.1] Reconcile `bench/cimaise/route-inventory.csv` against `bench/cimaise/php/app/Config/routes.php`, `media_routes.php`, `public/index.php`, `public/installer.php`, `bin/console`, `bin/image-worker.sh`, `public/sw.js` and each bundled plugin; add settings-dependent paths, conditional routes, aliases, entrypoints and method precedence. Classify both unregistered task classes with callers and packaging evidence. [Source: bench/cimaise/php/app/Config/routes.php] [Source: bench/cimaise/php/bin/console]
- [ ] T002 [Plan:0.1] For every inventoried unit, persist source-anchored contracts under `bench/cimaise/contracts/`: inputs, outputs, auth, middleware order, branches, error/status/header/body, mutations, filesystem effects, timing, nondeterminism, configuration, calls and concurrency. Trace controller/service code, Twig/JS and each bundled plugin; include site subpaths, client state, external integrations and failure cases. Empty lists require evidence, not guesses. [Source: bench/cimaise/php/app/Controllers] [Source: bench/cimaise/php/app/Views] [Source: bench/cimaise/php/plugins]
- [ ] T003 [Plan:0.2] Compare full SQLite/MySQL DDL and all migration versions, indexes, constraints, defaults, types, settings, transactions, locks and filesystem side effects; design isolated existing-installation fixtures and reversible/failed migration cases under `bench/cimaise/contracts/`. [Source: bench/cimaise/php/database/schema.sqlite.sql] [Source: bench/cimaise/php/database/schema.mysql.sql] [Source: bench/cimaise/php/database/migrations]
- [ ] T004 [Plan:0.3] Document the target module boundaries, request/session and file/DB ownership, update strategy, bundled-plugin integration and explicit exclusions under `bench/cimaise/contracts/`; map every contract to a requirement, implementation task and verification case. Resolve material design unknowns before G0, rather than assuming byte-level Twig or image parity is possible.
- [ ] T005 [Plan:0.1,0.2,0.3] Review and sign off G0: 100% of in-scope inventoried units have characterized contracts and owner/test mapping; all shared-state links and backend differences are resolved or explicitly proven irrelevant; plugin and external-service scope is explicit; no unreviewed route/command/branch is treated as complete. Update this plan when discovery changes it.

### Phase 1 — Safe reference and parity harness (after G0)

**1.1** Make repeatable isolated tests and baseline; REQ-025.

- [ ] T006 [Plan:1.1] Extend `bench/cimaise/parity.php` and add focused fixtures in `bench/cimaise/tests/` for isolated PHP/Rust roots, unique random ports, SQLite and dedicated MySQL databases, independent session cookies, seeded public/protected data and file snapshots. Inspect each upstream test's writes before using it. [Source: bench/cimaise/php/tests/Support/AppSandbox.php]
- [ ] T007 [Plan:1.1] Record the reference baseline using `composer test`, relevant PHPUnit cases and existing Playwright specs in disposable copies; compare status, selected headers, bodies/DOM, database, files and external effects. Normalize only identified nondeterminism, preserve security-relevant differences, and report each skip/error.

### Phase 2 — Foundations (after Phase 1)

**2.1** Config, persistence, transactions and paths; REQ-011, REQ-013,
REQ-022, REQ-023. **2.2** Session/auth/CSRF and access state; REQ-003,
REQ-004, REQ-009, REQ-021. **2.3** Shared middleware; REQ-021.

- [ ] T008 [Plan:2.1] Implement typed configuration, SQLite/MySQL connections, existing-schema access, transaction and safe filesystem primitives in `bench/cimaise/rust/src/`; prove both backend round trips, migration ordering and failure semantics without altering an original database. [Source: bench/cimaise/php/app/Config/bootstrap.php] [Source: bench/cimaise/php/database]
- [ ] T009 [Plan:2.2] Implement session/cookie lifecycle, login/remember/logout, role/fingerprint revocation, CSRF and per-album/NSFW grants in `bench/cimaise/rust/src/`; test invalid, expired, concurrent and password-change cases. [Source: bench/cimaise/php/app/Middlewares/AuthMiddleware.php] [Source: bench/cimaise/php/app/Middlewares/CsrfMiddleware.php]
- [ ] T010 [Plan:2.3] Implement ordered proxy, rate limiting, caching, compression, security headers, errors and flash/session middleware in `bench/cimaise/rust/src/`; prove per-client isolation and no private response/token cache leaks. [Source: bench/cimaise/php/app/Middlewares] [Source: bench/cimaise/php/public/index.php]

### Phase 3 — Public site (after Phase 2)

**3.1** Public routes and access; REQ-001–004.
**3.2** Views, localization, SEO, feeds, PWA and contact; REQ-002,
REQ-006, REQ-007, REQ-027, REQ-028.

- [ ] T011 [Plan:3.1] Implement all public route registration, pages, search, taxonomy, albums/collections, pagination and progressive gallery in `bench/cimaise/rust/src/`; update existing gallery behavior to honor characterized session, visibility and rate-limit rules. [Source: bench/cimaise/php/app/Controllers/Frontend] [Source: bench/cimaise/php/app/Config/routes.php]
- [ ] T012 [Plan:3.2] Port templates, translations, layout assets, feed/SEO/sitemap, PWA and contact behavior to `bench/cimaise/rust/`; retain escaping, subpath URLs, cache invalidation and configured provider failure behavior. [Source: bench/cimaise/php/app/Views] [Source: bench/cimaise/php/app/Services/FeedService.php] [Source: bench/cimaise/php/public/sw.js]

### Phase 4 — Administration (after Phases 2 and 3)

**4.1** Admin auth and CRUD; REQ-001, REQ-008, REQ-009.
**4.2** Site management, translations and observability; REQ-008, REQ-010,
REQ-027.

- [ ] T013 [Plan:4.1] Port dashboard, users, albums, collections, taxonomy, custom metadata, media management, permissions and associated templates in `bench/cimaise/rust/`; verify full create/edit/delete workflows, validation failures and persisted relations on both DBs. [Source: bench/cimaise/php/app/Controllers/Admin] [Source: bench/cimaise/php/app/Views]
- [ ] T014 [Plan:4.2] Port site settings, pages/text, templates/layout, typography, SEO/social, analytics, diagnostics, cache/log and command views to `bench/cimaise/rust/`; verify changes are reflected in public pages and caches. [Source: bench/cimaise/php/app/Controllers/Admin/SettingsController.php] [Source: bench/cimaise/php/app/Services/TranslationService.php]

### Phase 5 — Media and jobs (after Phases 2–4)

**5.1** Uploads, processing and queues; REQ-014–016, REQ-023.
**5.2** Secure media and download delivery; REQ-001, REQ-004, REQ-005,
REQ-016, REQ-022.

- [ ] T015 [Plan:5.1] Port upload validation, EXIF/metadata, source and variant generation, job enqueue/claim/retry and worker CLI into `bench/cimaise/rust/src/`; exercise supported image engines/formats, failure cleanup, restart and concurrent workers using a fixed media corpus. [Source: bench/cimaise/php/app/Services/UploadService.php] [Source: bench/cimaise/php/app/Services/ImageJobQueue.php] [Source: bench/cimaise/php/app/Tasks]
- [ ] T016 [Plan:5.2] Port public/protected/original/download routes, path resolution, streaming and configured offload to `bench/cimaise/rust/src/`; prove traversal rejection, outage fail-closed behavior, correct MIME/length/cache and authorization for each storage form. [Source: bench/cimaise/php/app/Config/media_routes.php] [Source: bench/cimaise/php/app/Controllers/Frontend/MediaController.php]

### Phase 6 — Bundled plugins only (after Phases 2–5)

**6.1** Bundled lifecycle, demo and maintenance; REQ-001, REQ-017–020,
REQ-029. **6.2** Remaining bundled features; REQ-010, REQ-017–019,
REQ-027.

- [ ] T017 [Plan:6.1] Implement internal activation/deactivation/uninstall and persisted settings for the five known bundled IDs in `bench/cimaise/rust/src/`; preserve only the ordering and hooks their observed behavior requires. Preserve `demo-mode` restrictions and `/admin/demo-seed` local auth/CSRF/no-double-dispatch and maintenance-mode admin bypass/noindex. Do not execute arbitrary PHP or load third-party packages. [Source: bench/cimaise/php/plugins/demo-mode] [Source: bench/cimaise/php/plugins/maintenance-mode] [Source: bench/cimaise/php/app/Support/PluginManager.php]
- [ ] T018 [Plan:6.2] Port `cimaise-analytics-pro`, `custom-templates-pro` and `hello-cimaise`, including bundled UI, translations, templates, database state, lifecycle side effects and interactions with the other two plugins in `bench/cimaise/rust/`. Compare enabled/disabled/upgraded and multi-plugin cases; preserve safely existing plugin data. [Source: bench/cimaise/php/plugins/cimaise-analytics-pro] [Source: bench/cimaise/php/plugins/custom-templates-pro] [Source: bench/cimaise/php/plugins/hello-cimaise]

### Phase 7 — Operations (after Phases 2–6)

**7.1** Commands and integrations; REQ-006, REQ-010, REQ-014,
REQ-028, REQ-030. **7.2** Installer and updater; REQ-011, REQ-012, REQ-022.

- [ ] T019 [Plan:7.1] Port in-scope `bin/console` commands and worker entrypoints to `bench/cimaise/rust/`, including aliases, flags, exits and side effects; classify the two unregistered classes, implement any production-reachable behavior, and explicitly exclude external-plugin signing commands. Test mail, CAPTCHA, GeoIP, Lensfun and updater dependencies via isolated local substitutes with reference-compatible failures. [Source: bench/cimaise/php/bin/console] [Source: bench/cimaise/php/app/Tasks]
- [ ] T020 [Plan:7.2] Port install/upgrade paths and operational packaging in `bench/cimaise/rust/`: SQLite/MySQL setup, existing-install detection, admin/settings creation, lock, migrations, backup, maintenance, interrupted update and recovery. Do not replace user content or relax updater integrity checks; test on disposable installations only. [Source: bench/cimaise/php/public/installer.php] [Source: bench/cimaise/php/app/Installer/Installer.php] [Source: bench/cimaise/php/tests/Lifecycle]

### Phase 8 — Conformance and benchmark (after Phases 1–7)

**8.1** Final scoped conformance; REQ-024, REQ-025, REQ-026, REQ-029.
**8.2** Reproducible performance report; REQ-026.

- [ ] T021 [Plan:8.1] Run the route/command/branch and plugin matrices on both DBs, full isolated security/media/install/update suites, browser journeys and repository checks; publish pass/fail/skip, unresolved gaps and explicit external-plugin exclusions in `bench/cimaise/README.md` and `docs/SPEC.md`. No full-scope claim with missing or failing in-scope cases.
- [ ] T022 [Plan:8.2] Create `bench/cimaise/run.sh` and fixture setup for realistic public gallery, protected/authenticated browsing, admin reads/writes, media and bundled-plugin scenarios. Only benchmark workloads with passing parity. Record raw output and environment; add reproducible results and limitations to `bench/RESULTS.md`, `bench/cimaise/README.md` and the root `README.md`. Do not invent speedups.

## Testing strategy and release gates

**Application type:** server-rendered HTML with JavaScript, HTTP APIs, CLI
and background worker. Critical journeys: fresh installation and admin login;
publish an album and upload images; browse/search and view variants; unlock a
password/NSFW album and deny unauthorized originals; manage settings and
plugins; restart/retry workers; upgrade and recover after failure.

**Primary validation stack:** Rust unit/integration tests plus isolated real
PHP and Rust HTTP processes; real SQLite and MySQL; local HTTP/mail doubles
for third-party services; Playwright in a disposable copy for browser
journeys. Reuse the discovered PHP PHPUnit and Playwright suites with the
minimum necessary edits and record any changes. `composer test` is the PHP
suite; `npx playwright test --workers=1` is the documented browser command.
The target's Cargo test command is
`cargo test --manifest-path bench/cimaise/rust/Cargo.toml`.

**Independent capability axes:**

| Axis | Primary | Fallback and gap |
|---|---|---|
| Infrastructure | Disposable MySQL plus SQLite, preferably containerized | Docker CLI was unavailable during planning; an isolated local MySQL server is acceptable if independently provisioned and version/config recorded. SQLite-only tests do **not** prove MySQL compatibility and cannot pass final G0/release gates. |
| Browser | Node + installed Playwright/Chromium | Node v26 was available; Playwright dependencies/browser availability were not established. HTTP tests can provide partial evidence if browser setup fails, but cannot prove JS, rendering, service-worker or browser workflows and cannot pass final browser gate. |
| External services | Local controlled protocol substitutes and representative errors | A missing provider means its integration stays unverified; never substitute production secrets or send test data externally. |
| Image engines | Required reference engines/formats in isolated environment | Missing engines leave their specific formats/fallback paths unverified; do not claim full image parity. |

Verify each prerequisite independently during execution, record exact
commands/errors, and never let Docker's absence suppress browser testing.
The upstream Playwright configuration serializes settings writers: preserve
that isolation. Some upstream tests drop tables, remove install markers, or
write signing keys: inspect each test first and run only against disposable,
dedicated roots and databases. No destructive operation may target the
reference checkout or pre-existing user data. Cleanup only known fixture paths.

Use shared test helpers for temporary roots, database creation/seeding, clock
control, authentication, process readiness and cleanup. Isolate PHP and Rust
database/file snapshots; compare after each stateful workflow. Run focused
tests per task and the full relevant suites at the gate. Capture exact
command, exit code, pass/fail/skip counts, backend, source revision,
normalizations and artifact locations. Final review checks route and branch
coverage, both database matrices, all five plugins, error/security paths,
file/transaction state and each independent capability axis.

In addition, run the repository's required workspace tests, no-default-feature
tests, Clippy, rustdoc and `scripts/spec-coverage.sh` as stated in `AGENTS.md`,
plus the separate Cimaise workspace tests and Clippy. Any failure or skipped
in-scope gate blocks a completion claim.

## Benchmark methodology

Use the same isolated fixture corpus, backend/version, deployment host,
transport, response semantics, compression, TLS choice, concurrency and
request mix. Pin PHP/Cargo builds and versions; report PHP workers/OPcache,
Rust runtime/workers, connection pooling, cache/session storage and warmup.
If session/cache configurations cannot be matched, quantify and disclose the
difference rather than claiming equivalent stacks. Benchmark read and
state-mutating journeys separately, reset data safely between runs, include
plugin-enabled and disabled cases, and verify responses/errors during load.
Use repeated, alternating runs with warmup and report per-run and aggregate
throughput, p50/p95/p99, error rate and CPU/memory, plus raw commands, tool
versions and hardware/OS. Report media bytes and fixture sizes. Do not use
single-threaded PHP development server numbers as representative production
PHP-FPM. Publish raw results and limitations; no winner or speedup claim
without comparable, passing-parity workloads.
