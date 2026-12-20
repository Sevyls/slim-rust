#!/bin/bash
# Benchmarks the Cimaise public pages: the Rust port (bench/cimaise/rust) against
# the PHP reference (bench/cimaise/php on nginx + PHP-FPM) on one seeded sandbox.
# Usage: bench/cimaise/run.sh   (DURATION=10s CONNS="1 64" FPM_CHILDREN=28 PHP_JIT=tracing|disable)
set -euo pipefail
cd "$(dirname "$0")"
CIM=$PWD
DURATION=${DURATION:-10s} CONNS=${CONNS:-"1 64"}
if [ "${CIMAISE_DB:-sqlite}" != sqlite ]; then
    echo "This benchmark requires SQLite; MySQL setup drops fixed database names." >&2
    exit 1
fi
mkdir -p "$CIM/../.run" "$CIM/../results/cimaise-runs"
RUN=$(mktemp -d "$CIM/../.run/cimaise.XXXXXX")
OUT=$(mktemp -d "$CIM/../results/cimaise-runs/run.XXXXXX")
mkdir -p "$RUN/tmp"
echo "Isolated run: $RUN"
echo "Results: $OUT"

cargo build -q --release --manifest-path rust/Cargo.toml
ROOT=$(TMPDIR="$RUN/tmp" php seed.php | tail -1)
source ./stack.sh
source ./parity.sh
trap stack_stop EXIT
stack_start "$ROOT" "$RUN"

COOKIE='Cookie: returning=1'
ALBUMS=$(sqlite3 "$ROOT/database/database.sqlite" "SELECT slug FROM albums ORDER BY id")
parity_pages / /album/missing $(printf '/album/%s ' $ALBUMS) || exit 1
parity_pages / /album/missing $(printf '/album/%s ' $ALBUMS) || exit 1
echo "parity: initial and repeat responses for /, /album/missing and $(echo "$ALBUMS" | wc -l | tr -d ' ') albums match, with and without a cookie"
python3 "$CIM/check_html_cache.py" "$RUST_URL" "$RUN/rust.sqlite" "$ROOT"

pids() { case $1 in rust) echo "$rust_pid" ;; php) echo "$fpm_pid $nginx_pid $(pgrep -P "$fpm_pid") $(pgrep -P "$nginx_pid")" ;; esac; }
cpu_s() { ps -o time= -p "$(pids "$1" | xargs | tr ' ' ,)" | awk -F: '{t=0; for (i=1;i<=NF;i++) t=t*60+$i; s+=t} END {printf "%.2f", s}'; }
rss_kb() { ps -o rss= -p "$(echo "$@" | xargs | tr ' ' ,)" | awk '{s+=$1} END {print s}'; }

bench() { # stack scenario path c [oha args...]
    local stack=$1 name=$1-$2 path=$3 c=$4 base=$RUST_URL; shift 4
    [ "$stack" = php ] && base=$PHP_URL
    oha -z 2s -c "$c" -w --no-tui --output-format quiet -H 'Host: cimaise.test:80' "$@" "$base$path" >/dev/null
    local before; before=$(cpu_s "$stack")
    oha -z "$DURATION" -c "$c" -w --no-tui --output-format json -H 'Host: cimaise.test:80' "$@" "$base$path" > "$OUT/$name-c$c.json"
    python3 -c 'import json, sys
with open(sys.argv[1]) as f:
    data = json.load(f)
statuses = data["statusCodeDistribution"]
errors = data["errorDistribution"]
if not statuses.get("200", 0) or any(code != "200" and count for code, count in statuses.items()) or errors:
    sys.exit(f"Unexpected benchmark responses in {sys.argv[1]}: {statuses}, {errors}")' "$OUT/$name-c$c.json"
    echo "$before $(cpu_s "$stack")" | awk '{printf "%.2f", $2 - $1}' > "$OUT/$name-c$c.cpu"
    echo "  $name c=$c done"
}

# first-visit: no cookie, so PHP serves its finished-HTML cache. returning: any
# cookie bypasses that cache and PHP renders Twig from its page_cache data.
for stack in rust php; do
    echo "$stack:"
    for c in $CONNS; do
        bench $stack home-first-visit / "$c"
        bench $stack home-returning / "$c" -H "$COOKIE"
        bench $stack album-first-visit /album/lisbon-2019 "$c"
        bench $stack album-returning /album/lisbon-2019 "$c" -H "$COOKIE"
    done
done
echo "{\"rust_rss_kb\": $(rss_kb "$(pids rust)"), \"php_fpm_rss_kb\": $(rss_kb "$fpm_pid" "$(pgrep -P "$fpm_pid")"), \
\"nginx_rss_kb\": $(rss_kb "$nginx_pid" "$(pgrep -P "$nginx_pid")"), \"fpm_children\": $FPM_CHILDREN, \"jit\": \"$PHP_JIT\", \
\"duration\": \"$DURATION\", \"php\": \"$(php -r 'echo PHP_VERSION;')\", \
\"cpu\": \"$(sysctl -n machdep.cpu.brand_string)\", \"cores\": $(sysctl -n hw.ncpu)}" > "$OUT/env.json"
python3 ../summarize.py "$OUT"
