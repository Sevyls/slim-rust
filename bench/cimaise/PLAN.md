# Cimaise benchmark port: plan

Goal: compare slim-rust with Slim 4 (PHP) on a real application's hot public
paths, with response parity proven before any number is reported. Reference:
`bench/cimaise/php` at `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd` (GPL-3.0-only);
target: the separate GPL workspace `bench/cimaise/rust`. Slim core stays MIT.

The complete production port (admin, installer, updater, image pipeline, CLI,
plugins, MySQL) is a ~100k-line rewrite. It is not needed to benchmark and is
kept as a deferred program in [PLAN-full-port.md](PLAN-full-port.md).

## Why not the full-port plan

That plan traces 30 requirements to 22 tasks, but it gates all implementation
behind characterizing 273 routes, 23 commands, the installer and five plugins
(G0), and reaches a benchmark only in its last phase. A benchmark needs the
requests a visitor actually sends, rendered the same way. The earlier
[example-project benchmark](../example-project/) used the same approach:
port the measured paths, prove parity on them, and disclose the rest.

## Scope

In scope: anonymous public reads, which are what a portfolio site serves.

| Workload | Route | Status |
|---|---|---|
| Home page HTML (classic template) | `GET /` | done, byte parity |
| Album page HTML (default template), 404, gates | `GET /album/{slug}` | done, byte parity |
| Progressive gallery JSON | `GET /api/home/gallery` | done, parity |
| RSS / Atom | `GET /feed.xml`, `GET /feed/atom` | done, parity |
| PWA manifest | `GET /site.webmanifest` | done, parity |
| Image revision marker | `GET /api/image-generation-revision` | done, parity |

Out of scope, with reason:
- Admin, login, CSRF, installer, updater, CLI, image worker, uploads,
  plugins: not on the anonymous read path. The Rust app returns 404 for them.
- MySQL: the benchmark uses SQLite for both stacks (one variable fewer).
- Sessions, NSFW consent and album unlock: anonymous visitors have none; the
  Rust port renders the no-session branch only and says so.
- Other home/album templates (11 home, ~14 gallery variants): one default
  template each exercises the same data path; others are untested.
- `/media/*` file serving: nginx-or-app static file throughput is not
  framework work; added only if time allows (Phase 4, not done).

## Design

- **Templates are not rewritten.** The Rust app loads the original
  `app/Views/**/*.twig` files through minijinja (the engine behind
  `slim-view`). A load-time translator rewrites the Twig-only syntax these
  templates use: `?:`/`??` ternaries, `elseif`, `starts with`, `apply`,
  `include … with {…}`, `_self`, ranges, and `for k, v`. PHP-semantics
  filters and functions (`e(strategy)`, `default`, `merge`, `json_encode`,
  `trans`, `csp_nonce`, …) are registered on the environment. Output
  formatting follows PHP (`null` → empty, `true` → `1`, floats without `.0`).
- **Data shaping is ported** from `PageController::home()`/`album()`,
  `index.php` globals (`TwigGlobalsCache`) and the services they call,
  limited to the anonymous branch.
- **Caching is disclosed, not hidden.** PHP serves cookie-less visitors from
  a finished-HTML file cache (`HtmlPageCache`) after the first render; any
  cookie bypasses it and PHP renders Twig from its `page_cache` data. The
  benchmark reports both ("first visit" and "returning visitor"), against
  Rust querying SQLite and rendering on every request.
  `// ponytail:` Rust has no HTML cache; add one if render cost ever matters.

## Phases

Status (2026-12-02): phases 1–3 and 5 are done; phase 4 is not. Parity is
byte-for-byte on the HTML (only per-request CSP nonces and gate CSRF tokens
are masked), so no whitespace normalization was needed. Results are in
[README.md](README.md#results).

Each phase ends with focused Rust tests (`// SPEC: CIM-n`), passing parity on
its routes, and updated README/SPEC entries. A failing case is not done.

### Phase 1: benchmark harness for the routes already ported
- `bench/cimaise/seed.php`: install through the real wizard in an
  `AppSandbox`, then seed a realistic corpus (categories, ~24 albums, ~20
  images each with sm/md/lg × jpg/webp variants, tags) into SQLite; copy the
  database for Rust so the stacks never share a file.
- `bench/cimaise/run.sh`: release build, PHP-FPM + nginx (from the
  example-project stack, OPcache/JIT on), Rust direct, parity first, then
  oha per route/concurrency, raw JSON into `bench/results/cimaise/`.
- Done when: parity passes on the seeded corpus and one run is recorded.

### Phase 2: home page
- Twig compatibility layer (`rust/src/twig/`) with unit tests per rewrite.
- Globals and home data (`rust/src/page.rs`), classic template.
- Parity: status, content type, and HTML with CSP nonces masked and
  whitespace normalized; any other normalization is listed in the README.
- Done when: `GET /` matches PHP on the seeded corpus and an empty site.

### Phase 3: album page
- `GET /album/{slug}`: public album, 404, and the password/NSFW gate pages.
- Done when: those cases match PHP.

### Phase 4 (optional): media
- `GET /media/{path}` for public variants with PHP's headers.

### Phase 5: results
- Alternating runs, warmup, c=1 and c=64; throughput, p50/p99, errors,
  server CPU and RSS; PHP cache-hit and render-forced columns.
- Results and limitations in `bench/RESULTS.md` and `bench/cimaise/README.md`.
  No speedup is claimed for a route without passing parity.

## Risks

- Twig/minijinja semantic gaps (PHP truthiness of `"0"`, `~` with `null`,
  float printing) surface as parity diffs; fix them in the layer, not by
  normalizing the diff away.
- PHP 8.6 is installed; the lockfile's Slim declares ≤ 8.5. One known
  `trim()` difference (form feed) fails a revision-marker case on 8.6.
- Both stacks and the load generator share one machine.
