# Results: slim-rust vs Slim 4 (PHP)

## Performance overview

These are measured throughput ratios, not predictions for other applications.
The framework numbers are 10-second runs; the application numbers are individual
five-second runs. All measurements below were made on 2026-12-02.

| Workload | Concurrency | Rust / PHP | Evidence |
|---|---:|---:|---|
| Slim framework: plaintext, JSON and routing | 1 or 64 connections | 3.1–4.5× | [Framework microbenchmark](#framework-microbenchmark) |
| slim-example-project: four optimized reads | 8 sessions | 1.35–2.24× | [Final results](results/example-project/run.kpOwAG/summary.md) |
| Cimaise: cached home and album, no cookie | 1 or 64 connections | 3.2–5.2× | [Finished-HTML cache](#cimaise-finished-html-cache) |
| Cimaise: home and album, with cookie | 1 or 64 connections | 1.1–1.4× | [Finished-HTML cache](#cimaise-finished-html-cache) |

For example, at eight sessions the Rust client list served 5,151 requests/s
versus PHP's 2,302, and the dashboard served 3,142 versus 2,250. At 64
connections, cached Cimaise home served 7,688 requests/s versus 1,663, and
cached album served 8,794 versus 1,704.

PHP ran behind nginx and PHP-FPM, while Rust served requests directly. The load
generator, application servers and databases shared one machine. PHP 8.6 was
outside the locked Slim version's declared support range. The example's Rust
sessions are in-memory without expiry; PHP uses files. Mail is discarded and
the Rust CAPTCHA check always fails. Cimaise's Rust HTML cache is SQLite-only,
does not serve cookie-bearing requests, and has no PHP-style page-data cache.
The Cimaise port covers a benchmark subset, not the complete application.
Parity checks cover selected requests with normalization; they do not prove
complete application equivalence. See the detailed sections below for run
conditions, correctness checks and remaining limitations.

## Framework microbenchmark

Run on 2026-12-02 with `bench/run.sh`. The setup is in [README.md](README.md). Raw oha JSON is in `results/`.

Apple M4 Pro, 14 cores · PHP 8.6.0 (nginx + PHP-FPM, OPcache, JIT tracing, 28 workers, Unix socket) · 10s per run

| Scenario | Conns | Rust req/s | PHP req/s | Rust ÷ PHP | Rust p50 / p99 ms | PHP p50 / p99 ms | Server CPU µs/req Rust / PHP | CPU ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| json | 1 | 25,887 | 5,861 | 4.4× | 0.038 / 0.050 | 0.168 / 0.202 | 13.7 / 139.2 | 10.2× |
| plaintext | 1 | 26,635 | 5,900 | 4.5× | 0.037 / 0.049 | 0.166 / 0.213 | 12.9 / 134.2 | 10.4× |
| post-json | 1 | 24,808 | 5,762 | 4.3× | 0.039 / 0.054 | 0.171 / 0.207 | 18.5 / 139.3 | 7.5× |
| route-param | 1 | 25,755 | 5,823 | 4.4× | 0.038 / 0.052 | 0.168 / 0.229 | 13.7 / 139.8 | 10.2× |
| json | 64 | 149,834 | 47,252 | 3.2× | 0.427 / 0.561 | 0.988 / 8.414 | 30.8 / 223.7 | 7.3× |
| plaintext | 64 | 149,402 | 48,899 | 3.1× | 0.428 / 0.552 | 1.145 / 3.218 | 28.8 / 215.0 | 7.5× |
| post-json | 64 | 148,782 | 46,069 | 3.2× | 0.430 / 0.602 | 0.989 / 8.697 | 32.3 / 231.1 | 7.2× |
| route-param | 64 | 149,137 | 46,834 | 3.2× | 0.429 / 0.562 | 1.104 / 4.939 | 31.6 / 221.7 | 7.0× |

Ceiling (bare hyper, no framework) c=1: 32,291 req/s, 8.2 µs CPU/req

Ceiling (bare hyper, no framework) c=64: 151,635 req/s, 19.8 µs CPU/req

Memory after the run (RSS): Rust 10.2 MB · PHP-FPM 293.4 MB + nginx 65.3 MB

## Reading it

- **Throughput: 3–4.5× more req/s.** At 64 connections Rust reaches ~99% of the
  measured bare-hyper throughput. This does not establish a performance ratio
  under different hardware or deployment conditions.
- **CPU per request is the fair number: 7–10× less.** Rust spends 13–32 µs of server CPU per
  request and PHP (FPM + nginx) 134–231 µs. Slim-rust adds ~5 µs (c=1) to ~11 µs (c=64) over
  bare hyper.
- **Latency:** at a single connection, p50 is 0.04 ms vs 0.17 ms. At 64 connections, Rust's p99
  stays at 0.6 ms while PHP's tail grows to 3–9 ms.
- **Memory: 10 MB vs ~360 MB** (28 FPM workers + nginx).
- The scenarios barely differ. Routing, JSON and body parsing are small next to request handling
  in both stacks.

## Tuning notes (PHP side)

The PHP setup was tuned before measuring, so the comparison is not against a strawman:
- FPM on a **Unix socket**: ~21k → ~45k req/s compared with TCP `127.0.0.1:9001`.
- **No FastCGI keep-alive** (`fastcgi_keep_conn`). With FPM `pm=static` it pins workers to idle
  nginx connections, and requests hang until nginx's 60 s timeout.
- 28 static workers. 14 was within noise; 56 produced 504s.
- OPcache/JIT per the [PHP 8.5 performance guide](https://phpbenchlab.com/php-8-5-performance-optimization-complete-guide/):
  `validate_timestamps=0`, `memory_consumption=512`, `max_accelerated_files=10000`, JIT
  `tracing` with a 128M buffer. JIT on vs off was within noise for these I/O-shaped routes, as
  the guide predicts for non-CPU-bound work.
- Composer `--classmap-authoritative`.

## Caveats

- The load generator (oha) runs on the same 14-core machine and competes for CPU.
- PHP-FPM re-bootstraps Slim on every request. App servers that keep the app in memory
  (FrankenPHP worker mode, RoadRunner, Swoole) should close part of the gap. They are planned in
  [README.md](README.md#plan-php-app-servers-frankenphp-roadrunner-swoole).
- Hello-world style routes measure framework and server overhead, not a real app with a database.

## Real application: slim-example-project

Run on 2026-12-02 using `DURATION=5s WARMUP=1s CONNS="1 8" bash bench/example-project/run.sh`.
Reference: [samuelgfeller/slim-example-project](https://github.com/samuelgfeller/slim-example-project)
at `11dbf6883f8c9636ddedb7371fd76de4a8d4840b`. Setup and scenarios are in
[README.md](README.md#real-application-slim-example-project); raw results are in
[run.MlkNHy](results/example-project/run.MlkNHy/).

Apple M4 Pro, 14 cores, macOS 27.2.1; Rust 1.100.1, PHP 8.6.0 with nginx 1.31.10,
28 PHP-FPM workers and OPcache/JIT tracing; MySQL 26.10.0; oha 1.17.0. Each result
is one five-second run after a one-second warmup; these are not repeated statistical
measurements.

| Scenario | Sessions | Rust req/s | PHP req/s | Rust / PHP | Rust p50 / max p99 ms | PHP p50 / max p99 ms |
|---|---:|---:|---:|---:|---:|---:|
| client-page | 1 | 526 | 293 | 1.80 | 1.83 / 2.64 | 3.37 / 4.29 |
| clients | 1 | 493 | 286 | 1.72 | 1.95 / 2.80 | 3.48 / 4.34 |
| dashboard | 1 | 530 | 296 | 1.79 | 1.81 / 3.16 | 3.31 / 4.14 |
| notes | 1 | 1,266 | 555 | 2.28 | 0.76 / 1.24 | 1.82 / 2.56 |
| panel-write | 1 | 2,410 | 765 | 3.15 | 0.39 / 0.76 | 1.26 / 1.94 |
| client-page | 8 | 1,718 | 2,179 | 0.79 | 4.61 / 5.86 | 3.66 / 4.26 |
| clients | 8 | 1,577 | 2,331 | 0.68 | 5.02 / 6.32 | 3.41 / 3.84 |
| dashboard | 8 | 1,739 | 2,317 | 0.75 | 4.56 / 6.25 | 3.42 / 4.24 |
| notes | 8 | 4,294 | 3,921 | 1.09 | 1.84 / 2.24 | 2.02 / 2.46 |

The 92 scripted responses matched after the normalizations described in the setup;
this is not a completeness or byte-for-byte parity claim. In a separate warm connection
check, 120 sequential PHP client-list requests created zero additional MySQL connections
(the status-query connection itself was subtracted). This establishes reuse for that
check, not for every worker or workload.

In an [earlier, excluded](results/example-project/run.HD7Zas/) eight-session panel-write run against the same account, Rust
returned 26,979 HTTP 500 responses out of 43,884, and PHP returned 16,582 out of 25,715.
Concurrent delete/insert operations can conflict on the preference's unique key. These
are correctness failures, not valid speed measurements; the table reports only the
single-session write. The two session stores have different concurrency and expiry
semantics, mail is discarded, and the Rust CAPTCHA check always fails. One machine
hosts the load generator, both stacks and MySQL. At eight sessions PHP was faster in
three of the four reported reads; no general framework-wide speed claim follows from
this short, single-machine experiment.

## Real application: Cimaise

Anonymous home and album pages of [Cimaise](https://github.com/fabiodalez-dev/Cimaise)
at `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd`, rendered by the original Twig
templates on both stacks. Setup, scope and caveats are in
[cimaise/README.md](cimaise/README.md).

The original **pre-cache baseline**, run on 2026-12-02 with
`bench/cimaise/run.sh` (10 s per run after a 2 s warmup).
Apple M4 Pro, 14 cores, macOS 27.2; Rust 1.100.1; PHP 8.6.0 with nginx 1.31.10,
28 PHP-FPM workers, OPcache and JIT tracing; oha 1.17.0. "First visit" sends no
cookie; "returning" sends one. Every response was 200. Raw oha output and CPU
counters are in [results/cimaise](results/cimaise/).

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

All 52 compared responses (home, an unknown album and 24 albums, each with and
without a cookie) were byte-identical apart from per-request CSP nonces and gate
CSRF tokens. In that run, PHP's "first visit" rows were served from its
finished-HTML cache; the Rust port had no page cache and rendered every request.
One machine hosts the load generator and both stacks; each result is a single run.

## Optimization follow-up

On 2026-12-02, the example-project runs used the same machine and settings as
above: five seconds after one second of warmup, with one or eight independent
sessions for the same admin account. The baseline and final runs each used a
fresh database. Numbers are individual runs, not confidence intervals.

| Rust scenario | Sessions | Before req/s | After req/s | Change | SELECTs/request before / after |
|---|---:|---:|---:|---:|---:|
| clients | 8 | 1,507 | 5,151 | +242% | 32 / 10 |
| client-page | 8 | 1,718 | 4,441 | +159% | 29 / 11 |
| dashboard | 8 | 1,560 | 3,142 | +101% | 28 / 15 |
| notes | 8 | 4,031 | 5,187 | +29% | 12 / 10 |

SELECT counts are MySQL global `Com_select` deltas for a single warm request
without concurrent load, collected in a separate baseline and in the final
run; they are not extrapolated from the throughput test. Authorization role
data is reused only within selected read requests. This introduces a
documented concurrent-role-change deviation (SPEC D20); mutation handlers
still check current database state. The final run matched 100 PHP responses,
including changed role privileges on the next request.

Raw example data: [baseline throughput](results/example-project/run.F6MEyc/),
[baseline query counts](results/example-project/run.wlvZpe/query-counts.csv),
and [final](results/example-project/run.kpOwAG/). In the final run PHP produced
2,302, 2,114, 2,250 and 3,850 req/s respectively for the four eight-session
scenarios. The stacks run sequentially on shared hardware; the session, mail,
CAPTCHA, PHP version and concurrent-write limitations described above remain.

The Rust filter saver now serializes replacements for an existing user and
rolls back failed replacements (SPEC D22). An isolated three-second check with
eight sessions concurrently writing two different panel sets produced 11,277
HTTP 500s out of 27,166 requests [before](results/example-project/panel-check.EMeqSF/),
and zero errors out of 19,649 [after](results/example-project/panel-check.QCf0hC/).
The final filter set was complete, and a separate concurrent MySQL test verified
both atomic replacement and rollback on duplicate input. PHP was not remeasured
in this check; this is a correctness comparison, not a throughput claim.

For Cimaise, the settings query already performed by cache middleware is now
reused by public page handlers within the request (SPEC D21). This removes a
duplicate settings read but has not demonstrated a reliable throughput gain.
For example, home first-visit Rust throughput was 134 → 132 req/s at one
connection and 870 → 910 at 64; album first-visit was 214 → 214 and
1,465 → 1,473. These are single five-second runs on shared hardware.
The [baseline](results/cimaise-runs/run.DVMqP6/) and
[final](results/cimaise-runs/run.H1KhZS/) both passed all 52 normalized page
comparisons. At this stage PHP used its finished-HTML cache while Rust did not;
the first-visit comparison was asymmetric.

Slim's middleware dispatcher now creates one boxed future per middleware
instead of two. Three short plaintext measurements on each version did not
show a clear throughput gain: median c=1 was 25,799 → 25,535 req/s and median
c=64 was 153,072 → 153,265 req/s, with substantial run-to-run variation.
These are not real-app or PHP comparisons. Raw results:
[before](results/framework-opt/before.OBn3sn/) and
[after](results/framework-opt/after.D1JU0Y/).

## Cimaise finished-HTML cache

The SQLite port now caches eligible anonymous, cookie-less home and album HTML
with request-specific CSP nonces, database/content invalidation and bounded
memory (SPEC CIM-10, D18). It does not cache returning-cookie requests and
does not implement PHP's separate page-data cache. See the
[Cimaise README](cimaise/README.md) for eligibility and limitations.

On the same machine and PHP configuration as above, this is one five-second
run per scenario after a two-second warmup. The harness passed 52 normalized
PHP/Rust page comparisons and checked cache hits, nonces, ETags, bypass,
gates and database/image-generation invalidation. Every measured response was
HTTP 200 with no transport errors. Raw results:
[run.44p83O](results/cimaise-runs/run.44p83O/).
An additional check repeated all 52 parity comparisons after warming the cache
([run.YsvuSn](results/cimaise-runs/run.YsvuSn/)); its throughput was not used
in the table because tests ran concurrently.

| Scenario | Connections | Rust req/s | PHP req/s | Rust / PHP |
|---|---:|---:|---:|---:|
| home, first visit | 1 | 981 | 310 | 3.2× |
| home, returning | 1 | 137 | 117 | 1.2× |
| album, first visit | 1 | 1,286 | 327 | 3.9× |
| album, returning | 1 | 223 | 173 | 1.3× |
| home, first visit | 64 | 7,688 | 1,663 | 4.6× |
| home, returning | 64 | 958 | 871 | 1.1× |
| album, first visit | 64 | 8,794 | 1,704 | 5.2× |
| album, returning | 64 | 1,586 | 1,152 | 1.4× |

Compared with the earlier five-second [pre-cache Rust run](results/cimaise-runs/run.H1KhZS/),
first-visit home throughput increased from 132 to 981 req/s at one connection
and 910 to 7,688 at 64; album increased from 214 to 1,286 and 1,473 to 8,794.
These are separate single runs, not confidence intervals. The returning-home
result at 64 connections used more server CPU per request than PHP
(12,826 vs 11,801 µs), and a preceding two-second run had slightly lower Rust
throughput than PHP. No general claim about unmeasured routes or workloads follows.
