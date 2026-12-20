#!/bin/bash
# Sourced by run.sh and the parity scripts. A disposable MySQL server with its
# own data directory under the run dir; only the process started here is stopped.
MYSQL_PORT=${MYSQL_PORT:-13306}
mysql_pid=

mysql_stop() {
    if [ -n "$mysql_pid" ]; then
        kill "$mysql_pid" 2>/dev/null || true
        wait "$mysql_pid" 2>/dev/null || true
    fi
    mysql_pid=
}

# mysql_start <run dir>: an empty server, root without password, on 127.0.0.1:$MYSQL_PORT.
mysql_start() {
    local run=$1 data=$1/mysql
    if lsof -nP -iTCP:"$MYSQL_PORT" -sTCP:LISTEN >/dev/null 2>&1; then
        echo "Port $MYSQL_PORT is already in use; set MYSQL_PORT." >&2
        return 1
    fi
    mkdir -p "$run/logs"
    if [ ! -d "$data/mysql" ]; then
        mysqld --no-defaults --initialize-insecure --datadir="$data" >"$run/logs/mysql-init.log" 2>&1 ||
            { echo "mysqld --initialize failed; see $run/logs/mysql-init.log" >&2; return 1; }
    fi
    mysqld --no-defaults --datadir="$data" --bind-address=127.0.0.1 --port="$MYSQL_PORT" \
        --socket="$data/mysqld.sock" --mysqlx=OFF --max-connections=500 \
        --log-error="$run/logs/mysqld.log" --pid-file="$data/mysqld.pid" &
    mysql_pid=$!
    for _ in $(seq 100); do
        mysql -uroot -h127.0.0.1 -P"$MYSQL_PORT" -e 'SELECT 1' >/dev/null 2>&1 && return 0
        sleep 0.2
    done
    echo "mysqld did not start; see $run/logs/mysqld.log" >&2
    return 1
}

# mysql_sql <statement...>
mysql_sql() { mysql -uroot -h127.0.0.1 -P"$MYSQL_PORT" "$@"; }
