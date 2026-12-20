#!/bin/bash
# Run from this directory or with bash bench/example-project/run.sh.
set -euo pipefail
EX=$(cd "$(dirname "$0")" && pwd)
DURATION=${DURATION:-3s}
WARMUP=${WARMUP:-1s}
CONNS=${CONNS:-"1 8"}
source "$EX/stack.sh"

for cmd in cargo curl lsof mysql mysqladmin mysqld nginx oha openssl php-fpm python3; do
    command -v "$cmd" >/dev/null || { echo "Missing required command: $cmd" >&2; exit 1; }
done
[ -f "$EX/php/vendor/autoload.php" ] || { echo "Install the reference app's Composer dependencies first." >&2; exit 1; }
if [ -e "$EX/env.php" ] || [ -e "$EX/php/config/env/env.php" ]; then
    echo "Remove or relocate the PHP secret env.php before running the isolated benchmark." >&2
    exit 1
fi
if [ ! -e "$EX/php/config/env/env.bench.php" ]; then
    cp "$EX/env.bench.loader.php" "$EX/php/config/env/env.bench.php"
fi
cmp -s "$EX/env.bench.loader.php" "$EX/php/config/env/env.bench.php" ||
    { echo "Existing PHP benchmark config differs from the loader; refusing to overwrite it." >&2; exit 1; }

mkdir -p "$EX/../.run" "$EX/../results/example-project"
RUN=$(mktemp -d "$EX/../.run/example-bench.XXXXXX")
OUT=$(mktemp -d "$EX/../results/example-project/run.XXXXXX")
trap stack_stop EXIT
echo "Isolated run: $RUN"
echo "Results: $OUT"
cargo build -q --release --manifest-path "$EX/rust/Cargo.toml"
start_mysql
start_apps parity
BENCH_ISOLATED=1 python3 "$EX/parity.py"
stop_apps
start_apps bench

login() {
    local base=$1 headers=$2 database=$3 status cookie
    status=$(curl -sS -o /dev/null -D "$headers" -w '%{http_code}' \
        -H 'Content-Type: application/x-www-form-urlencoded' \
        --data 'email=admin@user.com&password=12345678' "$base/login")
    [ "$status" = 302 ] || { echo "Login failed with HTTP $status for $base" >&2; return 1; }
    cookie=$(awk 'tolower($1) == "set-cookie:" {print $2}' "$headers" | tr -d '\r' | cut -d ';' -f 1 | tail -1)
    [ -n "$cookie" ] || { echo "Login did not return a session cookie for $base" >&2; return 1; }
    # Session setup is outside the measurement. Avoid throttling repeated setup logins
    # without disabling the app's security rules or touching a pre-existing database.
    mysql_cmd "$database" -e "UPDATE authentication_log SET created_at = '2000-01-01 00:00:00' WHERE email = 'admin@user.com' AND is_success = 1 ORDER BY id DESC LIMIT 1"
    printf '%s' "$cookie"
}

# After warmup, count new server connections for sequential requests. Each status query
# opens one connection itself, which is subtracted from the observed difference.
php_cookie=$(login "$PHP_URL" "$RUN/php-connection-check.headers" bench_php)
for _ in $(seq 1 40); do
    [ "$(curl -sS -o /dev/null -w '%{http_code}' -H "Cookie: $php_cookie" "$PHP_URL/clients")" = 200 ]
done
before=$(mysql_cmd -N -e "SHOW GLOBAL STATUS LIKE 'Connections'" | awk '{print $2}')
for _ in $(seq 1 120); do
    [ "$(curl -sS -o /dev/null -w '%{http_code}' -H "Cookie: $php_cookie" "$PHP_URL/clients")" = 200 ]
done
after=$(mysql_cmd -N -e "SHOW GLOBAL STATUS LIKE 'Connections'" | awk '{print $2}')
echo "$((after - before - 1))" > "$OUT/php-new-connections.txt"

# Measure SQL SELECTs for a single warm request without concurrent load.
printf 'stack,scenario,selects\n' > "$OUT/query-counts.csv"
for stack in rust php; do
    base=$RUST_URL
    [ "$stack" = php ] && base=$PHP_URL
    cookie=$(login "$base" "$RUN/$stack-query-check.headers" "bench_${stack}")
    for scenario in dashboard clients notes client-page; do
        path=/
        case "$scenario" in
            clients) path='/clients?status=1' ;;
            notes) path='/notes?client_id=1' ;;
            client-page) path='/clients/1' ;;
        esac
        [ "$(curl -sS -o /dev/null -w '%{http_code}' -H "Cookie: $cookie" "$base$path")" = 200 ]
        before=$(mysql_cmd -N -e "SHOW GLOBAL STATUS LIKE 'Com_select'" | awk '{print $2}')
        [ "$(curl -sS -o /dev/null -w '%{http_code}' -H "Cookie: $cookie" "$base$path")" = 200 ]
        after=$(mysql_cmd -N -e "SHOW GLOBAL STATUS LIKE 'Com_select'" | awk '{print $2}')
        printf '%s,%s,%s\n' "$stack" "$scenario" "$((after - before))" >> "$OUT/query-counts.csv"
    done
done

for stack in rust php; do
    base=$RUST_URL
    [ "$stack" = php ] && base=$PHP_URL
    for c in $CONNS; do
        case "$c" in *[!0-9]*|'') echo "Invalid concurrency: $c" >&2; exit 1;; esac
        [ "$c" -gt 0 ] || { echo "Concurrency must be positive." >&2; exit 1; }
        cookies=()
        for i in $(seq 1 "$c"); do
            cookies+=("$(login "$base" "$RUN/$stack-$c-$i.headers" "bench_${stack}")")
        done
        for scenario in dashboard clients notes client-page panel-write; do
            if [ "$scenario" = panel-write ] && [ "$c" -gt 1 ]; then continue; fi
            path=/ method=GET accept=text/html body=
            case "$scenario" in
                clients) path='/clients?status=1'; accept=application/json ;;
                notes) path='/notes?client_id=1'; accept=application/json ;;
                client-page) path='/clients/1' ;;
                panel-write) path='/dashboard-toggle-panel'; method=PUT; accept=application/json
                    body='{"panelIds":"[\"user-activity-panel\",\"new-notes-panel\"]"}' ;;
            esac
            # One independent session and one persistent HTTP connection per worker.
            pids=()
            for i in $(seq 1 "$c"); do
                args=(-c 1 -w --no-tui -m "$method" -H "Cookie: ${cookies[$((i-1))]}" -H "Accept: $accept")
                if [ "$method" = PUT ]; then args+=(-H 'Content-Type: application/json' -d "$body"); fi
                oha -z "$WARMUP" --output-format quiet "${args[@]}" "$base$path" >/dev/null &
                pids+=("$!")
            done
            for pid in "${pids[@]}"; do wait "$pid"; done
            pids=()
            for i in $(seq 1 "$c"); do
                args=(-c 1 -w --no-tui -m "$method" -H "Cookie: ${cookies[$((i-1))]}" -H "Accept: $accept")
                if [ "$method" = PUT ]; then args+=(-H 'Content-Type: application/json' -d "$body"); fi
                oha -z "$DURATION" --output-format json "${args[@]}" "$base$path" > "$OUT/$stack-$scenario-c$c-$i.json" &
                pids+=("$!")
            done
            for pid in "${pids[@]}"; do wait "$pid"; done
            echo "$stack $scenario c=$c complete"
        done
    done
done
printf '%s\n' "$DURATION" > "$OUT/duration.txt"
printf '%s\n' "$FPM_CHILDREN" > "$OUT/fpm-children.txt"
printf '%s\n' "$PHP_JIT" > "$OUT/php-jit.txt"
php -r 'echo PHP_VERSION, "\n";' > "$OUT/php-version.txt"
python3 "$EX/summarize.py" "$OUT" | tee "$OUT/summary.md"
