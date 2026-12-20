#!/bin/bash
# Run inside a disposable, root-owned Linux container with a disposable MySQL server.
set -euo pipefail
cd /workspace
[ "$(uname -s)" = Linux ] && [ "$(id -u)" = 0 ] || {
    echo "This script requires a disposable Linux container running as root." >&2
    exit 1
}

apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    nginx php-fpm php-cli php-sqlite3 php-mbstring php-xml php-curl php-zip \
    php-gd php-intl php-mysql composer sqlite3 default-mysql-client lsof \
    procps curl openssl locales
for locale in en_US de_CH fr_CH; do
    localedef -i "$locale" -f UTF-8 "$locale"
    localedef -i "$locale" -f UTF-8 "$locale.UTF-8"
done
cargo install oha --version 1.17.0 --locked

COMPOSER_ALLOW_SUPERUSER=1 composer install --no-interaction --no-progress --no-dev \
    --working-dir=/workspace/bench/example-project/php
COMPOSER_ALLOW_SUPERUSER=1 composer install --no-interaction --no-progress --no-dev \
    --working-dir=/workspace/bench/cimaise/php

mkdir -p /opt/homebrew/etc
ln -s /etc/nginx /opt/homebrew/etc/nginx
php_fpm=$(find /usr/sbin -maxdepth 1 -name 'php-fpm[0-9]*' -type f | sort -V | tail -1)
[ -n "$php_fpm" ] || { echo "PHP-FPM executable not found." >&2; exit 1; }
ln -s "$php_fpm" /usr/local/bin/php-fpm

# These changes apply only to the workflow's disposable checkout.
perl -pi -e '
    s/^\[www\]$/[www]\nuser = root\ngroup = root/;
    s/\bphp-fpm -y\b/php-fpm -R -y/g;
    s/^worker_processes auto;$/user root;\nworker_processes 1;/;
' bench/run.sh bench/cimaise/stack.sh bench/example-project/stack.sh
perl -pi -e '
    s/sysctl -n machdep\.cpu\.brand_string/uname -m/g;
    s/sysctl -n hw\.ncpu/nproc/g;
' bench/run.sh bench/cimaise/run.sh
perl -pi -e 's/OUT=\$PWD\/results/OUT=\$PWD\/results-linux-ci/' bench/run.sh
perl -pi -e 's/-d session\.save_path=/-d session.cookie_samesite=Lax -d session.save_path=/' \
    bench/example-project/stack.sh
perl -pi -e '
    s@(\s+include /opt/homebrew/etc/nginx/fastcgi_params;)@$1\n            fastcgi_param SERVER_PORT 80;@
' bench/cimaise/stack.sh

# The separate MySQL container is fresh and private to this workflow.
perl -0777 -pi -e '
    s/for port in "\$MYSQL_PORT" "\$RUST_PORT" "\$PHP_PORT"; do/for port in "\$RUST_PORT" "\$PHP_PORT"; do/
        or die "MySQL port check not found\n";
    s/    mysqld --no-defaults --initialize-insecure.*?    mysql_cmd -e \x27SELECT 1\x27 >\/dev\/null/    MYSQL_PASSWORD=podman-bench-test\n    mysql_cmd -e \x27SELECT 1\x27 >\/dev\/null/s
        or die "MySQL initialization block not found\n";
' bench/example-project/stack.sh
perl -pi -e 's/ mysqladmin mysqld nginx / mysqladmin nginx /' bench/example-project/run.sh
# Replay the two independent sessions in lockstep to reduce timestamp drift on
# slow container filesystems; retain the existing normalization and assertions.
perl -0777 -pi -e '
    s/        out\.append\(\{"req": f"\{method\} \{path\}", "status": res\.status, "headers": sorted\(hdrs\), "body": raw\}\)\n    return out/        yield {"req": f"{method} {path}", "status": res.status, "headers": sorted(hdrs), "body": raw}/
        or die "Parity response collection not found\n";
    s/    results = \{\}\n    for name, base in APPS\.items\(\):\n        results\[name\] = run\(base\)/    results = {"php": [], "rust": []}\n    for php, rust in zip(run(APPS["php"]), run(APPS["rust"]), strict=True):\n        results["php"].append(php)\n        results["rust"].append(rust)/
        or die "Parity replay loop not found\n";
' bench/example-project/parity.py
ready=0
for _ in $(seq 1 60); do
    if MYSQL_PWD=podman-bench-test mysqladmin --no-defaults --protocol=TCP \
        -h 127.0.0.1 -P 23306 -u root ping >/dev/null 2>&1; then
        ready=1
        break
    fi
    sleep 2
done
[ "$ready" = 1 ] || { echo "Disposable MySQL server is not ready." >&2; exit 1; }

cargo test --workspace --all-features
DURATION=3s CONNS=8 FPM_CHILDREN=2 PHP_JIT=disable bash bench/run.sh
php -r '
    $files = array_merge(glob("bench/results-linux-ci/rust-*.json"),
        glob("bench/results-linux-ci/php-*.json"), glob("bench/results-linux-ci/hyper-*.json"));
    if (count($files) !== 9) {
        fwrite(STDERR, "Expected nine framework benchmark results.\n");
        exit(1);
    }
    foreach ($files as $file) {
        $data = json_decode(file_get_contents($file), true, 512, JSON_THROW_ON_ERROR);
        $codes = $data["statusCodeDistribution"];
        if (empty($codes["200"]) || count($codes) !== 1 || !empty($data["errorDistribution"])) {
            fwrite(STDERR, "Unexpected benchmark responses in $file\n");
            exit(1);
        }
    }
'
DURATION=3s CONNS=8 FPM_CHILDREN=2 PHP_JIT=disable bash bench/cimaise/run.sh
DURATION=1s WARMUP=1s CONNS=1 FPM_CHILDREN=2 PHP_JIT=disable \
    bash bench/example-project/run.sh
