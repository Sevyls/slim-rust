#!/bin/bash
# Development parity check: starts both stacks on an already seeded sandbox
# and compares the given paths (default: the benchmarked public pages).
# Usage: [CIMAISE_DB=mysql] bench/cimaise/check.sh <sandbox root> [path...]
# Differing responses are saved under bench/.run/cimaise-check/diffs-<time>.
set -euo pipefail
cd "$(dirname "$0")"
ROOT=$1; shift
RUN=$PWD/../.run/cimaise-check
export PARITY_DIFFS=$RUN/diffs-$(date +%Y%m%d-%H%M%S)
mkdir -p "$PARITY_DIFFS"
cargo build -q --release --manifest-path rust/Cargo.toml
source ./mysql.sh
source ./stack.sh
source ./parity.sh
trap 'stack_stop' EXIT
stack_start "$ROOT" "$RUN"
if [ $# = 0 ]; then
    if [ "${CIMAISE_DB:-sqlite}" = mysql ]; then
        set -- / /album/missing $(mysql_sql -N cimaise_bench -e 'SELECT CONCAT("/album/", slug) FROM albums ORDER BY id')
    else
        set -- / /album/missing $(sqlite3 "$ROOT/database/database.sqlite" "SELECT '/album/' || slug FROM albums ORDER BY id")
    fi
fi
status=0
parity_pages "$@" && echo "parity: $# paths match, with and without a cookie" || status=1
if [ -z "${NO_FLOWS:-}" ]; then
    python3 -I "$CIM/flow.py" "$RUST_URL" "$PHP_URL" "$PARITY_DIFFS" ${FLOWS:-} || status=1
fi
exit $status
