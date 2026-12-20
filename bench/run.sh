#!/bin/bash
# Benchmarks bench/rust (slim-rust) against bench/php (Slim 4 on nginx + PHP-FPM) with oha.
# Usage: bench/run.sh            (DURATION=10s CONNS="1 64" FPM_CHILDREN=28 PHP_JIT=tracing|disable to override)
set -euo pipefail
cd "$(dirname "$0")"
BENCH=$PWD RUN=$PWD/.run OUT=$PWD/results
DURATION=${DURATION:-10s} CONNS=${CONNS:-"1 64"} FPM_CHILDREN=${FPM_CHILDREN:-28} PHP_JIT=${PHP_JIT:-tracing}
RUST=http://127.0.0.1:8081 PHP=http://127.0.0.1:8082 HYPER=http://127.0.0.1:8083
mkdir -p "$RUN/logs" "$OUT"

cat > "$RUN/php-fpm.conf" <<CONF
[global]
pid = $RUN/php-fpm.pid
error_log = $RUN/logs/php-fpm.log
daemonize = no
[www]
listen = $RUN/php-fpm.sock
listen.backlog = 4096
pm = static
pm.max_children = $FPM_CHILDREN
pm.max_requests = 0
CONF

cat > "$RUN/nginx.conf" <<CONF
worker_processes auto;
pid nginx.pid;
error_log logs/nginx.log;
events { worker_connections 4096; }
http {
    access_log off;
    keepalive_requests 1000000;
    upstream fpm { server unix:$RUN/php-fpm.sock; }
    server {
        listen 127.0.0.1:8082 backlog=4096;
        root $BENCH/php/public;
        location / {
            include /opt/homebrew/etc/nginx/fastcgi_params;
            fastcgi_param SCRIPT_FILENAME \$document_root/index.php;
            fastcgi_param SCRIPT_NAME /index.php;
            fastcgi_pass fpm;
        }
    }
}
CONF

pids=()
cleanup() { kill "${pids[@]}" 2>/dev/null || true; nginx -p "$RUN" -c "$RUN/nginx.conf" -s quit 2>/dev/null || true; }
trap cleanup EXIT

(cd .. && cargo build -q --release -p bench-rust)
(cd php && composer install -q --no-dev --classmap-authoritative)
../target/release/bench-rust & pids+=($!)
../target/release/baseline & pids+=($!)
# OPcache/JIT values from phpbenchlab.com's PHP 8.5 performance guide.
php-fpm -y "$RUN/php-fpm.conf" -d memory_limit=128M \
    -d opcache.enable=1 -d opcache.validate_timestamps=0 -d opcache.memory_consumption=512 \
    -d opcache.max_accelerated_files=10000 -d opcache.jit="$PHP_JIT" -d opcache.jit_buffer_size=128M & pids+=($!)
nginx -p "$RUN" -c "$RUN/nginx.conf"
for url in $RUST $PHP $HYPER; do
    for _ in $(seq 50); do curl -sf "$url/" >/dev/null && break; sleep 0.1; done
done

# Both apps must answer identically before anything is measured.
JSON='{"name":"Ada","tags":["a","b"],"active":true}'
check() { diff <(curl -s "$RUST$1" "${@:2}") <(curl -s "$PHP$1" "${@:2}") >/dev/null || { echo "Responses differ for $1"; exit 1; }; }
check / ; check /hello/world ; check /users/2 ; check /echo -X POST -H 'Content-Type: application/json' -d "$JSON"
[ "$(curl -s -o /dev/null -w '%{http_code}' $RUST/users/9)$(curl -s -o /dev/null -w '%{http_code}' $PHP/users/9)" = 404404 ]

rss_kb() { ps -o rss= -p "$(pgrep -d, "$1")" | awk '{s+=$1} END {print s}'; }
# Total CPU seconds (user + system) of the processes serving a stack.
procs() { case $1 in rust) echo bench-rust ;; hyper) echo baseline ;; php) echo 'php-fpm|nginx' ;; esac; }
cpu_s() { ps -o time= -p "$(pgrep -d, -f "$(procs "$1")")" | awk -F: '{t=0; for (i=1;i<=NF;i++) t=t*60+$i; s+=t} END {printf "%.2f", s}'; }

bench() { # stack scenario url c [oha args...]
    local stack=$1 name=$1-$2 url=$3 c=$4; shift 4
    oha -z 2s -c "$c" -w --no-tui --output-format quiet "$@" "$url" >/dev/null    # warmup
    local before; before=$(cpu_s "$stack")
    oha -z "$DURATION" -c "$c" -w --no-tui --output-format json "$@" "$url" > "$OUT/$name-c$c.json"
    echo "$before $(cpu_s "$stack")" | awk '{printf "%.2f", $2 - $1}' > "$OUT/$name-c$c.cpu"
    echo "  $name c=$c done"
}

for stack in rust php; do
    base=$RUST; [ $stack = php ] && base=$PHP
    echo "$stack:"
    for c in $CONNS; do
        bench $stack plaintext "$base/" "$c"
        bench $stack route-param "$base/hello/world" "$c"
        bench $stack json "$base/users/2" "$c"
        bench $stack post-json "$base/echo" "$c" -m POST -H 'Content-Type: application/json' -d "$JSON"
    done
done
echo "bare hyper (ceiling):"
for c in $CONNS; do bench hyper plaintext "$HYPER/" "$c"; done
echo "{\"rust_rss_kb\": $(rss_kb bench-rust), \"php_fpm_rss_kb\": $(rss_kb php-fpm), \"nginx_rss_kb\": $(rss_kb nginx), \
\"fpm_children\": $FPM_CHILDREN, \"jit\": \"$PHP_JIT\", \"duration\": \"$DURATION\", \"php\": \"$(php -r 'echo PHP_VERSION;')\", \
\"cpu\": \"$(sysctl -n machdep.cpu.brand_string)\", \"cores\": $(sysctl -n hw.ncpu)}" > "$OUT/env.json"
python3 "$BENCH/summarize.py" "$OUT"
