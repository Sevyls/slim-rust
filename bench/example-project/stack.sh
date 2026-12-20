#!/bin/bash
# Sourced by run.sh. All processes and databases belong to this invocation.
EX=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
MYSQL_PORT=${MYSQL_PORT:-23306}
RUST_PORT=${RUST_PORT:-18091}
PHP_PORT=${PHP_PORT:-18092}
FPM_CHILDREN=${FPM_CHILDREN:-28}
PHP_JIT=${PHP_JIT:-tracing}
RUST_URL="http://127.0.0.1:$RUST_PORT"
PHP_URL="http://127.0.0.1:$PHP_PORT"
export RUST_URL PHP_URL

mysql_pid= rust_pid= fpm_pid= nginx_pid=

stop_apps() {
    local pid
    for pid in "$rust_pid" "$fpm_pid" "$nginx_pid"; do
        if [ -n "$pid" ]; then
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        fi
    done
    rust_pid= fpm_pid= nginx_pid=
}

stack_stop() {
    stop_apps
    if [ -n "$mysql_pid" ]; then
        kill "$mysql_pid" 2>/dev/null || true
        wait "$mysql_pid" 2>/dev/null || true
        mysql_pid=
    fi
}

mysql_cmd() {
    MYSQL_PWD="$MYSQL_PASSWORD" mysql --no-defaults --protocol=TCP -h 127.0.0.1 -P "$MYSQL_PORT" -u root "$@"
}

start_mysql() {
    local port db
    for port in "$MYSQL_PORT" "$RUST_PORT" "$PHP_PORT"; do
        if lsof -nP -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then
            echo "Port $port is already in use; choose another port." >&2
            return 1
        fi
    done
    mkdir -p "$RUN/mysql" "$RUN/logs" "$RUN/sessions"
    mysqld --no-defaults --initialize-insecure --datadir="$RUN/mysql" --log-error="$RUN/logs/mysql-init.log"
    MYSQL_PASSWORD=$(openssl rand -hex 24)
    printf "ALTER USER 'root'@'localhost' IDENTIFIED BY '%s';\n" "$MYSQL_PASSWORD" > "$RUN/mysql-bootstrap.sql"
    chmod 600 "$RUN/mysql-bootstrap.sql"
    mysqld --no-defaults --datadir="$RUN/mysql" --socket="$RUN/mysql.sock" \
        --port="$MYSQL_PORT" --bind-address=127.0.0.1 --mysqlx=OFF \
        --skip-log-bin --max-connections=256 --init-file="$RUN/mysql-bootstrap.sql" \
        --log-error="$RUN/logs/mysql.log" &
    mysql_pid=$!
    for _ in $(seq 100); do
        if MYSQL_PWD="$MYSQL_PASSWORD" mysqladmin --no-defaults --protocol=TCP -h 127.0.0.1 -P "$MYSQL_PORT" -u root ping >/dev/null 2>&1; then
            break
        fi
        kill -0 "$mysql_pid" 2>/dev/null || { echo "MySQL failed; see $RUN/logs/mysql.log" >&2; return 1; }
        sleep 0.2
    done
    mysql_cmd -e 'SELECT 1' >/dev/null
    for db in parity_php parity_rust bench_php bench_rust; do
        mysql_cmd -e "CREATE DATABASE \`$db\`"
        # The dump's DROP statements are unnecessary in a new database.
        sed '/^DROP TABLE IF EXISTS /d' "$EX/seed.sql" | mysql_cmd "$db"
    done
}

start_apps() {
    local phase=$1 url ready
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
env[LANG] = en_US.UTF-8
env[LANGUAGE] = de_CH:fr_CH:en_US
CONF
    cat > "$RUN/nginx.conf" <<CONF
daemon off;
worker_processes auto;
pid $RUN/nginx.pid;
error_log $RUN/logs/nginx.log;
events { worker_connections 4096; }
http {
    access_log off;
    include /opt/homebrew/etc/nginx/mime.types;
    keepalive_requests 1000000;
    upstream fpm { server unix:$RUN/php-fpm.sock; }
    server {
        listen 127.0.0.1:$PHP_PORT backlog=4096;
        root $EX/php/public;
        location / { try_files \$uri /index.php\$is_args\$args; }
        location = /index.php {
            include /opt/homebrew/etc/nginx/fastcgi_params;
            fastcgi_param SCRIPT_FILENAME \$document_root/index.php;
            fastcgi_param SCRIPT_NAME /index.php;
            fastcgi_param APP_ENV bench;
            fastcgi_param BENCH_MYSQL_PORT $MYSQL_PORT;
            fastcgi_param BENCH_MYSQL_PASSWORD $MYSQL_PASSWORD;
            fastcgi_param BENCH_DATABASE ${phase}_php;
            fastcgi_pass fpm;
        }
    }
}
CONF
    TZ=Europe/Zurich ADDR="127.0.0.1:$RUST_PORT" \
        DATABASE_URL="mysql://root:$MYSQL_PASSWORD@127.0.0.1:$MYSQL_PORT/${phase}_rust" \
        "$EX/rust/target/release/slim-example-project" >"$RUN/logs/rust-$phase.log" 2>&1 &
    rust_pid=$!
    php-fpm -y "$RUN/php-fpm.conf" -d memory_limit=128M -d 'error_reporting=E_ALL & ~E_DEPRECATED' \
        -d session.save_path="$RUN/sessions" \
        -d opcache.enable=1 -d opcache.validate_timestamps=0 -d opcache.memory_consumption=512 \
        -d opcache.max_accelerated_files=10000 -d opcache.jit="$PHP_JIT" -d opcache.jit_buffer_size=128M &
    fpm_pid=$!
    nginx -p "$RUN" -c "$RUN/nginx.conf" &
    nginx_pid=$!
    for url in "$RUST_URL" "$PHP_URL"; do
        ready=0
        for _ in $(seq 100); do
            if [ "$(curl -s -o /dev/null -w '%{http_code}' "$url/login")" = 200 ]; then ready=1; break; fi
            sleep 0.1
        done
        [ "$ready" = 1 ] || { echo "App at $url failed readiness; see $RUN/logs" >&2; return 1; }
    done
}
