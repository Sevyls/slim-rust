# slim-rust vs Slim (PHP) benchmark

The same app twice, with the same routes, middleware order and byte-identical responses:
- [rust/src/main.rs](rust/src/main.rs): slim-rust, release build
- [php/public/index.php](php/public/index.php): Slim 4 + slim/psr7, nginx + PHP-FPM

| Route | Scenario |
|---|---|
| `GET /` | plaintext: framework overhead |
| `GET /hello/{name}` | route-param: placeholder routing |
| `GET /users/{id}` | json: JSON encoding |
| `POST /echo` | post-json: body parsing + JSON |

`rust/src/bin/baseline.rs` is bare hyper with no framework. It shows the machine's loopback ceiling.

```bash
bench/run.sh
```

Defaults: `DURATION=10s CONNS="1 64" FPM_CHILDREN=28 PHP_JIT=tracing`.

Needs `brew install php composer nginx oha`. Results go to `bench/results/`, and the summary
is printed as Markdown ([RESULTS.md](RESULTS.md)).

## Linux and CI

The benchmark scripts currently target macOS with Homebrew; they do not run unchanged on
Debian Linux. They assume Homebrew nginx paths, an unversioned `php-fpm` executable and
macOS `sysctl` keys. Linux also needs PHP-FPM pool settings, the Cimaise FastCGI port,
and the example project's locale and session settings adapted. The example benchmark
requires MySQL; MariaDB does not support its MySQL initialization options.

The GitHub Actions Linux workflow tests a disposable checkout in Podman. It applies
these compatibility adjustments only to that copy, starts a separate MySQL 8.4
container, runs the workspace tests and short runs of all three benchmarks, including
their parity checks. The example's two sessions are replayed in lockstep to reduce
timestamp drift. These runs test functionality, not performance. The PHP example
reference does not commit a Composer lockfile, so its dependencies may change over time.

For either platform, initialize both pinned reference checkouts before running the
application benchmarks:

```bash
git submodule update --init --recursive
composer install --no-dev --working-dir=bench/example-project/php
composer install --no-dev --working-dir=bench/cimaise/php
```

The Linux CI setup requires Podman, access to the Rust and MySQL images, and package
registries. See [the workflow](../.github/workflows/linux.yml) and
[linux-ci.sh](linux-ci.sh) for the exact container setup and adjustments.

## Real application: slim-example-project

The second benchmark compares the
[Slim example project](https://github.com/samuelgfeller/slim-example-project) with its
[slim-rust port](example-project/rust/). The reference revision is
`11dbf6883f8c9636ddedb7371fd76de4a8d4840b`. The PHP checkout is a separate Git
repository: make sure it and its Composer dependencies exist at `example-project/php`.
The benchmark supplies its own PHP environment loader; it does not overwrite an existing
different loader or a secret `env.php`.

On macOS with Homebrew PHP, nginx, MySQL and oha installed:

```bash
bash bench/example-project/run.sh
# Optional: DURATION=5s WARMUP=1s CONNS="1 8" bash bench/example-project/run.sh
bash bench/example-project/check-concurrent-panel.sh
```

The script builds the Rust app, starts its own password-protected MySQL instance and
separate PHP-FPM, nginx, and Rust processes, and uses four newly seeded databases. It
does not reuse or reset an existing database. Defaults are MySQL port 23306, Rust port
18091, and PHP port 18092; override `MYSQL_PORT`, `RUST_PORT`, or `PHP_PORT` if needed.
Only processes started by the script are stopped. The private run directory, including
its database and logs, is retained under `.run/` for inspection; each run uses roughly
200 MB. Raw oha results go into a new directory under `results/example-project/`.
The run also records MySQL `Com_select` deltas for one warm request per read scenario,
without concurrent load, in `query-counts.csv`.

Before benchmarking, 100 sequential requests exercise multiple accounts, HTML and JSON,
authentication, validation, authorization, reads and writes. The comparison masks
session IDs and current timestamps, normalizes HTML whitespace, ignores selected
transport headers, and sorts only activity rows with exactly equal timestamps. PHP's
query does not specify their relative order. This is a targeted comparison, not proof
of full application parity or byte-identical HTML.

The load test covers dashboard HTML (`GET /`), client list JSON (`GET /clients?status=1`),
notes JSON (`GET /notes?client_id=1`), a client page (`GET /clients/1`), and a panel
preference write (`PUT /dashboard-toggle-panel`). Each worker uses a distinct session,
but all sessions belong to the same admin account. Session-setup login records are
backdated in the isolated benchmark databases to avoid the app's login throttle; login
is not measured. Only the single-session panel write is reported: concurrent writes
to the same account can still fail in PHP. The separate concurrent-panel check runs
an isolated MySQL transaction test and eight Rust sessions with two competing filter
sets; it rejects HTTP errors and mixed or partial final sets. This is a correctness
check, not a PHP/Rust throughput comparison. Non-200 responses or transport errors
fail the main run rather than being included as throughput.

Each concurrent worker is a separate single-connection oha process. Reported throughput
is the sum of worker rates; p50 is the median of worker p50 values and p99 is the
maximum worker p99, not a pooled percentile. The generator and both stacks share one
machine and one MySQL server; PHP is behind nginx and PHP-FPM, while Rust is served
directly. The Rust sessions are in memory with no expiry; PHP uses files. Both use a
null mail transport for this benchmark; Rust's CAPTCHA verification always fails. See
[RESULTS.md](RESULTS.md#real-application-slim-example-project) for the measured run,
connection-reuse check, and limitations.

## Plan: PHP app servers (FrankenPHP, RoadRunner, Swoole)

Not built yet. PHP-FPM re-bootstraps Slim on every request. These three boot the app once per
worker and keep it in memory, which is the main thing they change. The demo app is stateless,
so it is safe under worker mode.

**Common rules**, so every column is comparable:
- Same `index.php` app definition. The routes move into `php/app.php` (returns `$app`), and each
  runtime gets a thin entry script.
- The run checks byte-identical responses against Rust before measuring, as it does today.
- 28 workers (the tuned FPM value) and the same OPcache/JIT flags (`opcache.enable_cli=1` for
  the CLI-based servers).
- The same oha scenarios, server CPU µs/request, and RSS. Each runtime's process names go into
  `procs()` in `run.sh`.
- The PHP version is recorded per runtime. FrankenPHP embeds its own PHP, which may not be 8.6.

| Runtime | Install | Entry point | Port |
|---|---|---|---|
| FrankenPHP worker mode | `brew install dunglas/frankenphp/frankenphp` (official tap) | `php/frankenphp-worker.php`: `$app = require app.php;` then a loop over `frankenphp_handle_request(fn () => $app->run())`. `php/Caddyfile`: `frankenphp { worker php/frankenphp-worker.php 28 }` | 8084 |
| FrankenPHP classic (optional, free) | same binary | `php_server` on `php/public` without the worker directive (per-request bootstrap like FPM) | 8085 |
| RoadRunner 3.3 | `brew install roadrunner`; `composer require spiral/roadrunner-http` | `php/rr-worker.php`: `PSR7Worker` with slim/psr7 factories, `while ($req = $worker->waitRequest()) $worker->respond($app->handle($req));`. `php/.rr.yaml`: `http.address 127.0.0.1:8086`, `pool.num_workers 28`, logs off | 8086 |
| Swoole 6.3 | `pecl install swoole` (compiles against Homebrew PHP 8.6). Afterwards the `extension="swoole.so"` line PECL adds to `php.ini` is removed, and the server loads it with `-d extension=swoole`, so FPM stays untouched | `php/swoole-server.php`: `Swoole\Http\Server`, `worker_num 28`. `onRequest` converts the Swoole request to a slim/psr7 `ServerRequest`, calls `$app->handle()`, and copies status, headers and body back (~30 lines, no bridge package) | 8087 |

**`run.sh` changes:**
- A `STACKS` variable (default `rust php`) and one start function per stack.
- `summarize.py` prints one column per stack per scenario, relative to Rust.

**Risks:**
- Swoole 6.3 may not compile on PHP 8.6. The fallback is OpenSwoole 26.x, or the run is
  reported as skipped.
- FrankenPHP's embedded PHP version differs from 8.6. That is reported, not hidden.
- A 10 s run can't show worker-mode memory growth. RSS is still measured after the run.
