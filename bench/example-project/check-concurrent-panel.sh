#!/bin/bash
# Exercise concurrent preference replacements on an isolated Rust/MySQL stack.
set -euo pipefail
EX=$(cd "$(dirname "$0")" && pwd)
source "$EX/stack.sh"
for cmd in cargo curl lsof mysql mysqladmin mysqld nginx oha openssl php-fpm ruby; do
    command -v "$cmd" >/dev/null || { echo "Missing required command: $cmd" >&2; exit 1; }
done
[ -f "$EX/php/vendor/autoload.php" ] || { echo "Reference Composer dependencies are missing." >&2; exit 1; }
if [ -e "$EX/env.php" ] || [ -e "$EX/php/config/env/env.php" ]; then
    echo "Remove or relocate the PHP secret env.php before running the isolated test." >&2
    exit 1
fi
if [ ! -e "$EX/php/config/env/env.bench.php" ]; then
    cp "$EX/env.bench.loader.php" "$EX/php/config/env/env.bench.php"
fi
cmp -s "$EX/env.bench.loader.php" "$EX/php/config/env/env.bench.php" ||
    { echo "Existing PHP benchmark config differs; refusing to overwrite it." >&2; exit 1; }
mkdir -p "$EX/../.run" "$EX/../results/example-project"
RUN=$(mktemp -d "$EX/../.run/panel-check.XXXXXX")
OUT=$(mktemp -d "$EX/../results/example-project/panel-check.XXXXXX")
trap stack_stop EXIT
echo "Isolated run: $RUN"
echo "Results: $OUT"
cargo build -q --release --manifest-path "$EX/rust/Cargo.toml"
start_mysql
start_apps bench
BENCH_ISOLATED=1 DATABASE_URL="mysql://root:$MYSQL_PASSWORD@127.0.0.1:$MYSQL_PORT/bench_rust" \
    cargo test --manifest-path "$EX/rust/Cargo.toml" concurrent_replacements_are_atomic -- --ignored

cookies=()
for i in $(seq 1 8); do
    status=$(curl -sS -o /dev/null -D "$RUN/login-$i.headers" -w '%{http_code}' \
        -H 'Content-Type: application/x-www-form-urlencoded' \
        --data 'email=admin@user.com&password=12345678' "$RUST_URL/login")
    [ "$status" = 302 ] || { echo "Login failed with HTTP $status" >&2; exit 1; }
    cookie=$(awk 'tolower($1) == "set-cookie:" {print $2}' "$RUN/login-$i.headers" | tr -d '\r' | cut -d ';' -f 1 | tail -1)
    [ -n "$cookie" ] || { echo "Login did not return a cookie" >&2; exit 1; }
    cookies+=("$cookie")
    mysql_cmd bench_rust -e "UPDATE authentication_log SET created_at = '2000-01-01 00:00:00' WHERE email = 'admin@user.com' AND is_success = 1 ORDER BY id DESC LIMIT 1"
done
pids=()
for i in $(seq 1 8); do
    body='{"panelIds":"[\"user-activity-panel\",\"new-notes-panel\"]"}'
    if [ "$((i % 2))" = 0 ]; then
        body='{"panelIds":"[\"unassigned-panel\",\"recently-assigned-panel\"]"}'
    fi
    oha -z 3s -c 1 -w --no-tui -m PUT -H "Cookie: ${cookies[$((i-1))]}" \
        -H 'Accept: application/json' -H 'Content-Type: application/json' -d "$body" \
        --output-format json "$RUST_URL/dashboard-toggle-panel" > "$OUT/worker-$i.json" &
    pids+=("$!")
done
for pid in "${pids[@]}"; do wait "$pid"; done
mysql_cmd -N bench_rust -e "SELECT filter_id FROM user_filter_setting WHERE user_id = 1 AND module = 'dashboard-panel' ORDER BY filter_id" > "$OUT/final-filters.txt"
ruby -rjson -e '
  files, final = ARGV[0...-1], ARGV[-1]
  codes = Hash.new(0)
  errors = 0
  files.each do |f|
    d = JSON.parse(File.read(f))
    worker_codes = d["statusCodeDistribution"] || {}
    abort("No responses in #{f}") if worker_codes.empty?
    worker_codes.each { |k, v| codes[k] += v }
    errors += (d["errorDistribution"] || {}).values.sum
  end
  puts "Statuses: #{codes}; transport errors: #{errors}"
  abort("Concurrent requests failed") if codes.empty? || codes.any? { |k, v| k != "200" && v > 0 } || errors > 0
  filters = File.readlines(final, chomp: true)
  allowed = [["new-notes-panel", "user-activity-panel"], ["recently-assigned-panel", "unassigned-panel"]]
  abort("Mixed or partial final filter set: #{filters}") unless allowed.include?(filters)
' "$OUT"/worker-*.json "$OUT/final-filters.txt"
