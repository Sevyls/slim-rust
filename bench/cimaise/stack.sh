#!/bin/bash
# Sourced by run.sh. Starts PHP-FPM + nginx on a seeded sandbox and the Rust app
# on a private copy of its database (SQLite file, or for CIMAISE_DB=mysql the
# `cimaise_bench_rust` schema on the server from mysql.sh). Only processes
# started here are stopped.
CIM=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
RUST_PORT=${RUST_PORT:-18093}
PHP_PORT=${PHP_PORT:-18094}
FPM_CHILDREN=${FPM_CHILDREN:-28}
PHP_JIT=${PHP_JIT:-tracing}
RUST_URL="http://127.0.0.1:$RUST_PORT"
PHP_URL="http://127.0.0.1:$PHP_PORT"
export RUST_URL PHP_URL

rust_pid= fpm_pid= nginx_pid=

stack_stop() {
    local pid
    for pid in "$rust_pid" "$fpm_pid" "$nginx_pid"; do
        if [ -n "$pid" ]; then
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        fi
    done
    rust_pid= fpm_pid= nginx_pid=
}

# stack_start <sandbox root> <run dir>
stack_start() {
    local root=$1 run=$2 port url ready
    for port in "$RUST_PORT" "$PHP_PORT"; do
        if lsof -nP -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then
            echo "Port $port is already in use; set RUST_PORT/PHP_PORT." >&2
            return 1
        fi
    done
    mkdir -p "$run/logs" "$run/sessions"
    local rust_db
    if [ "${CIMAISE_DB:-sqlite}" = mysql ]; then
        mysql_sql -e 'DROP DATABASE IF EXISTS cimaise_bench_rust; CREATE DATABASE cimaise_bench_rust CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci'
        mysqldump -uroot -h127.0.0.1 -P"$MYSQL_PORT" --single-transaction --set-gtid-purged=OFF cimaise_bench | mysql_sql cimaise_bench_rust
        rust_db=cimaise_bench_rust
    else
        cp "$root/database/database.sqlite" "$run/rust.sqlite"
        rust_db=$run/rust.sqlite
    fi
    cat > "$run/php-fpm.conf" <<CONF
[global]
pid = $run/php-fpm.pid
error_log = $run/logs/php-fpm.log
daemonize = no
[www]
listen = $run/php-fpm.sock
listen.backlog = 4096
pm = static
pm.max_children = $FPM_CHILDREN
pm.max_requests = 0
clear_env = no
CONF
    cat > "$run/nginx.conf" <<CONF
daemon off;
worker_processes auto;
pid $run/nginx.pid;
error_log $run/logs/nginx.log;
events { worker_connections 4096; }
http {
    access_log off;
    include /opt/homebrew/etc/nginx/mime.types;
    keepalive_requests 1000000;
    upstream fpm { server unix:$run/php-fpm.sock; }
    server {
        listen 127.0.0.1:$PHP_PORT backlog=4096;
        root $root/public;
        location / { try_files \$uri /index.php\$is_args\$args; }
        location = /index.php {
            include /opt/homebrew/etc/nginx/fastcgi_params;
            fastcgi_param SCRIPT_FILENAME \$document_root/index.php;
            fastcgi_param SCRIPT_NAME /index.php;
            fastcgi_pass fpm;
        }
    }
}
CONF
    ADDR="127.0.0.1:$RUST_PORT" CIMAISE_ROOT="$root" DB_DATABASE="$rust_db" \
        "$CIM/rust/target/release/cimaise-rust" >"$run/logs/rust.log" 2>&1 &
    rust_pid=$!
    php-fpm -y "$run/php-fpm.conf" -d memory_limit=256M -d 'error_reporting=E_ALL & ~E_DEPRECATED' \
        -d session.save_path="$run/sessions" \
        -d opcache.enable=1 -d opcache.validate_timestamps=0 -d opcache.memory_consumption=512 \
        -d opcache.max_accelerated_files=20000 -d opcache.jit="$PHP_JIT" -d opcache.jit_buffer_size=128M &
    fpm_pid=$!
    nginx -p "$run" -c "$run/nginx.conf" &
    nginx_pid=$!
    for url in "$RUST_URL" "$PHP_URL"; do
        ready=0
        for _ in $(seq 100); do
            if [ "$(curl -s -o /dev/null -w '%{http_code}' "$url/feed.xml")" = 200 ]; then ready=1; break; fi
            sleep 0.1
        done
        [ "$ready" = 1 ] || { echo "App at $url failed readiness; see $run/logs" >&2; return 1; }
    done
}
