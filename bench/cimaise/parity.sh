#!/bin/bash
# Sourced by run.sh and check.sh: compares Rust and PHP responses (status,
# headers and body). Per-request values (CSP nonce, CSRF tokens, session ids,
# dates, cache validators) are masked; everything else must match byte for byte.

# normalize: status, lower-cased sorted headers without transport noise, then the body.
normalize() {
    python3 -I "$CIM/normalize.py"
}

fetch() {
    curl -s -D - -o - -H 'Host: cimaise.test:80' "$@" | normalize
}

# parity_pages <path...>: each path with and without a cookie.
parity_pages() {
    local failures=0 path cookie diffdir=${PARITY_DIFFS:-}
    for path in "$@"; do
        for cookie in "" "Cookie: returning=1"; do
            if ! cmp -s <(fetch ${cookie:+-H "$cookie"} "$RUST_URL$path") <(fetch ${cookie:+-H "$cookie"} "$PHP_URL$path"); then
                echo "Responses differ for $path ${cookie:+($cookie)}"
                failures=$((failures + 1))
                if [ -n "$diffdir" ]; then
                    local name; name=$(echo "$path${cookie:+-cookie}" | tr '/?&=' '____')
                    fetch ${cookie:+-H "$cookie"} "$RUST_URL$path" > "$diffdir/$name.rust"
                    fetch ${cookie:+-H "$cookie"} "$PHP_URL$path" > "$diffdir/$name.php"
                fi
            fi
        done
    done
    [ "$failures" = 0 ]
}
