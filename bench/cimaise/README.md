# Cimaise benchmark

The Rust benchmark is derived from [Cimaise](https://github.com/fabiodalez-dev/Cimaise)
and licensed under [GPL-3.0-only](rust/LICENSE). Keep the reference project in
`php/` and the Rust license text when redistributing.

The reference application is [Cimaise](https://github.com/fabiodalez-dev/Cimaise),
revision `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd`. Its manifest and license file
specify GPL-3.0-only. The Rust application is a separate GPL-3.0-only workspace;
the slim-rust core remains MIT-licensed.

This is a **benchmark port**, not a production replacement: it serves what an
anonymous visitor of a portfolio requests, and nothing else. The scope and the
reasons for it are in [PLAN.md](PLAN.md); the full-application plan is deferred
in [PLAN-full-port.md](PLAN-full-port.md).

| Route | Rust | Parity with PHP |
|---|---|---|
| `GET /` (home, classic template) | `src/home.rs` | byte-for-byte |
| `GET /album/{slug}` (album page, 404, password and NSFW gates) | `src/album.rs` | byte-for-byte |
| `GET /api/home/gallery` | `src/gallery.rs` | body; random order normalized |
| `GET /feed.xml`, `GET /feed/atom` | `src/feed.rs` | body and cache headers |
| `GET /site.webmanifest` | `src/manifest.rs` | body, cache headers, icon cache |
| `GET /api/image-generation-revision` | `src/main.rs` | body and headers |

Everything else (admin, login, installer, updater, CLI, image worker, uploads,
plugins, `/media`, MySQL, sessions) is not ported. Do not expose this port to
untrusted traffic.

## How the pages are rendered

The Rust app renders Cimaise's **original Twig templates**. `src/twig/` translates
each template to minijinja when it is loaded (operator precedence, `?:`/`??`,
`include … with`, `_self` macros, arrow functions, loop-variable scoping) and
registers Twig's filters with PHP semantics (string conversion, `htmlspecialchars`,
`json_encode` flags, PHP `date()` formats). `src/views.rs` ports the app's Twig
extensions, and `src/page.rs` the globals from `index.php` and
`TwigGlobalsCache`, `buildSeo`, and the cache and security headers. The data
shaping in `src/home.rs` and `src/album.rs` follows `PageController::home()` and
`album()` for an anonymous visitor, including PHP's date-seeded Mt19937 shuffle,
so the home page's "random" images come out in the same order as PHP's.

Features outside the seeded corpus fail with a 500 error instead of rendering
differently (SPEC D19): the grid home templates and `?template=` previews,
custom gallery and page templates, the template switcher, album block layouts,
custom metadata fields and film references. LQIP placeholders, uploaded fonts,
the Google Fonts hint and header tags are not ported.

## Running

```bash
bench/cimaise/run.sh                       # seed, parity, benchmark, summary
DURATION=2s CONNS=1 bench/cimaise/run.sh   # quick check
cargo test --manifest-path bench/cimaise/rust/Cargo.toml
php bench/cimaise/parity.php               # the JSON/XML endpoints, isolated sandbox
```

`run.sh` needs PHP 8.x with `pdo_sqlite`, nginx, php-fpm, `oha` and `sqlite3`.
It only accepts SQLite; the separate MySQL fixture drops fixed database names
and must not be used against a shared server.
It installs Cimaise through its real web installer in a sandbox
(`seed.php`), then seeds 6 categories, 10 tags and 24 albums with 20 images
each and 16 variants per image (480 images, 7,680 variants). One album is
password-protected, one is NSFW and one is a draft. Every third album title
contains `&` and `<`. The Rust app gets its own copy of the database.
Each run retains a new sandbox under `bench/.run/` and writes results to a new
directory under `bench/results/cimaise-runs/`; existing results are not overwritten.

Before measuring, `run.sh` requires every response to match: `/`, an unknown
album and all 24 album URLs, each with and without a cookie, on an initial and
a repeat pass (104 comparisons of normalized status, headers and body).
Per-request values, cache validators and
transport headers are normalized by `normalize.py`. The harness also exercises
cache hits, fresh CSP nonces, ETag revalidation, cookie/query/HEAD bypass,
gated pages and SQLite invalidation before measuring. It rejects benchmark
responses other than HTTP 200 and transport errors.

The Rust finished-HTML cache is enabled for SQLite home and public album GETs
without cookies or query strings. It is process-local, keeps at most 2,000
entries and 64 MiB of HTML for up to 600 seconds, and substitutes a fresh nonce
on each response. SQLite commits, the image-generation revision and pending
state, and the UTC day invalidate entries. Personalized, token-bearing,
restricted and error responses are not stored. MySQL bypasses this cache.
Unlike PHP, Rust has no page-data cache; see SPEC D18 for the differences.

Configuration of the Rust binary: `ADDR`, `CIMAISE_ROOT` (the Cimaise
installation: `.env`, `version.json`, templates, translations, Vite manifest),
`CIMAISE_DATABASE` (SQLite file), `CIMAISE_PUBLIC_DIR`, `CIMAISE_REVISION_FILE`,
`CIMAISE_BASE_PATH` and `APP_TIMEZONE`. Without `CIMAISE_ROOT` only the JSON and
XML endpoints are served.

## Results

The following is the **original pre-cache baseline**, run on 2026-12-02 with
`bench/cimaise/run.sh` (10 s per run after a 2 s warmup).
Apple M4 Pro, 14 cores, macOS 27.2; Rust 1.100.1; PHP 8.6.0 with nginx 1.31.10,
28 PHP-FPM workers, OPcache and JIT tracing; oha 1.17.0. "First visit" sends no
cookie; "returning" sends one. Every response was 200. Raw oha output and CPU
counters are in [results/cimaise](../results/cimaise/).

| Scenario | Conns | Rust req/s | PHP req/s | Rust ÷ PHP | Rust p50 / p99 ms | PHP p50 / p99 ms | Server CPU µs/req Rust / PHP |
|---|---:|---:|---:|---:|---:|---:|---:|
| home, first visit | 1 | 161 | 353 | 0.5× | 6.18 / 6.71 | 2.77 / 3.59 | 6,596 / 3,061 |
| home, returning | 1 | 160 | 126 | 1.3× | 6.20 / 6.91 | 7.85 / 8.75 | 6,619 / 8,128 |
| album, first visit | 1 | 267 | 368 | 0.7× | 3.73 / 4.14 | 2.66 / 3.50 | 4,117 / 2,911 |
| album, returning | 1 | 267 | 190 | 1.4× | 3.73 / 4.11 | 5.20 / 6.05 | 4,112 / 5,446 |
| home, first visit | 64 | 1,079 | 1,896 | 0.6× | 58.3 / 78.4 | 27.2 / 92.5 | 12,108 / 4,857 |
| home, returning | 64 | 1,073 | 965 | 1.1× | 58.8 / 74.5 | 53.1 / 167.9 | 12,269 / 11,124 |
| album, first visit | 64 | 1,856 | 1,865 | 1.0× | 33.9 / 43.9 | 30.7 / 78.1 | 6,986 / 4,887 |
| album, returning | 64 | 1,871 | 1,328 | 1.4× | 33.6 / 44.8 | 38.8 / 125.5 | 6,876 / 7,944 |

RSS after the run: Rust 349 MB, PHP-FPM 824 MB plus nginx 74 MB.

In short: where both stacks render the page (a visitor with any cookie), Rust is
1.1–1.4× faster per request, with much lower tail latency at 64 connections.
PHP's finished-HTML cache for cookie-less visitors beats Rust's full render on the
home page by about 2×; on the smaller album page the two tie at 64 connections.
Rust uses more CPU per request at 64 connections than at 1 (allocator and cache
pressure from 64 concurrent half-megabyte renders on 14 cores shared with oha).

Two fixes came out of the first run. SQLite's bundled build counts every
allocation under one process-wide mutex, which serialized the Rust server at 64
connections (348 album req/s, 27 ms CPU per request); the app now switches that
off at startup. The SQLite pool is sized at twice the core count (28 here, the
same as PHP-FPM's workers) instead of sqlx's default of 10.

## What the numbers mean

- **Two PHP paths.** For a visitor without cookies, PHP serves a finished page
  from its HTML cache after the first render (it only substitutes the CSP nonce).
  Any cookie (consent, analytics, a returning visitor) bypasses that cache: PHP
  then renders Twig from its `page_cache` data, still without querying the albums.
  The Rust port has neither cache: it runs 13–16 SQLite queries and renders
  the template on every request (SPEC D18). The "first visit" rows therefore
  compare a PHP cache hit with a full Rust render.
- **Template engine.** The Rust render time is dominated by minijinja interpreting
  the translated templates (about 4 ms of the home page's ~6 ms; the SQLite reads
  are most of the rest). Twig compiles templates to PHP, which OPcache and the JIT
  execute. Profiling showed the port's own filters and helpers at under 10% of the
  render time.
- **Pages are large.** The home page is about 456 KB and the album page about
  293 KB of HTML, so these numbers mostly measure rendering, not routing. No
  compression is requested (PHP compresses by default when the client asks).
- One machine hosts the load generator and both stacks; each result is a single
  run after a two-second warmup, not a repeated statistical measurement.

The later settings reuse and finished-HTML cache measurements are documented in
[RESULTS.md](../RESULTS.md#cimaise-finished-html-cache). The original
explanations above describe the pre-cache baseline, not the current Rust port.

## Known issues in the reference

- **`safe_html` does not sanitize.** Cimaise's `SecurityTwigExtension::sanitizeHtml`
  prepends a `<meta charset>` tag before parsing, so the DOM walk that strips
  `<script>`, event handlers and `javascript:` URLs never reaches the content: the
  album body is rendered as written (after libxml normalization). Anyone who can
  edit an album can therefore store script for every visitor. The port reproduces
  the reference's output for parity, including this behavior.
- PHP 8.6 is outside the locked Slim version's declared support range and added
  form feed to `trim()`'s default characters; the Rust port follows PHP 8.2–8.5,
  so one revision-marker case of `parity.php` fails on 8.6 (18 of 19 pass). See
  the [PHP trim changelog](https://www.php.net/manual/en/function.trim.php).
