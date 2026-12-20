<?php

declare(strict_types=1);

// Installs Cimaise through its real web installer in an isolated sandbox
// (under TMPDIR), seeds a portfolio corpus and prints the sandbox root.
// Usage: TMPDIR=<run dir> [CIMAISE_DB=mysql MYSQL_PORT=13306] php seed.php [reference checkout]
// MySQL mode installs into a fresh `cimaise_bench` database on a disposable
// server (see mysql.sh): it drops that database first.

$reference = realpath($argv[1] ?? __DIR__ . '/php');
if ($reference === false) {
    throw new RuntimeException('Supply the PHP reference directory');
}
require $reference . '/tests/Support/AppSandbox.php';

$mysql = getenv('CIMAISE_DB') === 'mysql';
$mysqlPort = (int) (getenv('MYSQL_PORT') ?: 13306);
$databaseFields = ['db_type' => 'sqlite', 'db_database' => 'database.sqlite'];
if ($mysql) {
    $root = new PDO("mysql:host=127.0.0.1;port=$mysqlPort", 'root', '', [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
    $root->exec('DROP DATABASE IF EXISTS cimaise_bench');
    $root->exec('CREATE DATABASE cimaise_bench CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci');
    $databaseFields = ['db_type' => 'mysql', 'db_host' => '127.0.0.1', 'db_port' => (string) $mysqlPort,
        'db_database' => 'cimaise_bench', 'db_username' => 'root', 'db_password' => ''];
}

$sandbox = AppSandbox::create();
$sandbox->startServer(['APP_TIMEZONE' => 'UTC']);
try {
    // AppSandbox::installThroughWizard with the database step's fields chosen here.
    $page = $sandbox->request('/installer.php?step=database');
    if (!preg_match('/name="_csrf"[^>]*value="([a-f0-9]{64})"/', $page['body'], $match)) {
        throw new RuntimeException('Installer not reachable (HTTP ' . $page['status'] . ')');
    }
    $email = 'admin@bench.test';
    $password = 'Bench-Test-123!';
    $steps = [
        'database' => $databaseFields,
        'admin' => ['admin_name' => 'Suite Tester', 'admin_email' => $email, 'admin_password' => $password,
            'admin_password_confirm' => $password, 'admin_language' => 'en'],
        'settings' => ['site_title' => 'Lumen Portfolio', 'site_description' => 'Installed by the test suite',
            'site_copyright' => '© Test', 'site_email' => $email, 'site_language' => 'en', 'admin_language' => 'en',
            'timezone' => 'UTC', 'date_format' => 'Y-m-d', 'home_template' => 'classic', 'gallery_template_id' => '4',
            'cache_enabled' => '1', 'compression_enabled' => '1'],
        'install' => [],
    ];
    foreach ($steps as $step => $fields) {
        $response = $sandbox->request('/installer.php?step=' . $step, ['_csrf' => $match[1]] + $fields);
        if ($response['status'] >= 400 || stripos($response['body'], 'fatal error') !== false) {
            throw new RuntimeException("Installer step '$step' failed (HTTP {$response['status']})");
        }
    }
    if (!is_file($sandbox->root . '/storage/tmp/.installed')) {
        throw new RuntimeException('The installer did not complete');
    }
} finally {
    $sandbox->stopServer();
}

$db = $mysql
    ? new PDO("mysql:host=127.0.0.1;port=$mysqlPort;dbname=cimaise_bench;charset=utf8mb4", 'root', '', [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION])
    : $sandbox->database();
$db->beginTransaction();
$setting = $db->prepare(($mysql ? 'REPLACE' : 'INSERT OR REPLACE') . ' INTO settings (`key`, `value`, `type`) VALUES (?, ?, ?)');
$setting->execute(['site.description', json_encode('Analog and digital photography by Ada Lumen.'), 'string']);

$category = $db->prepare('INSERT INTO categories (name, slug, sort_order, parent_id) VALUES (?, ?, ?, ?)');
$categories = [];
foreach (['Travel', 'Portraits', 'Street', 'Nature'] as $i => $name) {
    $category->execute([$name, strtolower($name), $i, null]);
    $categories[] = (int) $db->lastInsertId();
}
foreach (['Europe', 'Asia'] as $i => $name) {
    $category->execute([$name, strtolower($name), $i, $categories[0]]);
    $categories[] = (int) $db->lastInsertId();
}

$tag = $db->prepare('INSERT INTO tags (name, slug) VALUES (?, ?)');
$tags = [];
foreach (['Film', 'Black & White', 'Golden Hour', 'Night', 'Mountains', 'Sea', 'City', 'Fog', 'Summer', 'Winter'] as $name) {
    $tag->execute([$name, trim(preg_replace('/[^a-z0-9]+/', '-', strtolower($name)), '-')]);
    $tags[] = (int) $db->lastInsertId();
}

$album = $db->prepare('INSERT INTO albums (title, slug, category_id, excerpt, body, shoot_date, published_at, is_published, password_hash, is_nsfw, sort_order) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
$albumTag = $db->prepare('INSERT INTO album_tag (album_id, tag_id) VALUES (?, ?)');
// The admin always mirrors the primary category into the pivot.
$albumCategory = $db->prepare('INSERT INTO album_category (album_id, category_id) VALUES (?, ?)');
$image = $db->prepare('INSERT INTO images (album_id, original_path, file_hash, width, height, mime, alt_text, caption, iso, aperture, shutter_speed, focal_length, custom_camera, custom_lens, process, sort_order) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
$variant = $db->prepare('INSERT INTO image_variants (image_id, variant, format, path, width, height, size_bytes) VALUES (?, ?, ?, ?, ?, ?, ?)');
$cover = $db->prepare('UPDATE albums SET cover_image_id = ? WHERE id = ?');
$places = ['Lisbon', 'Kyoto', 'Dolomites', 'Hebrides', 'Marrakesh', 'Oslo', 'Naples', 'Hokkaido'];
$cameras = ['Leica M6', 'Nikon F3', 'Fujifilm X-T5', 'Canon AE-1'];
$breakpoints = ['sm' => 768, 'md' => 1200, 'lg' => 1920, 'xl' => 2560, 'xxl' => 3840];

for ($a = 0; $a < 24; $a++) {
    $place = $places[$a % count($places)];
    $title = $place . ' ' . (2019 + intdiv($a, 8)) . ($a % 3 === 0 ? ' — Notes & <Light>' : '');
    // One password-protected, one NSFW and one draft album exercise visibility rules.
    $album->execute([
        $title,
        strtolower($place) . '-' . (2019 + intdiv($a, 8)),
        $categories[$a % count($categories)],
        "A series from $place.",
        "<p>Shot over several days in $place. Mostly <em>early mornings</em>.</p>",
        sprintf('20%02d-%02d-15', 19 + intdiv($a, 8), 1 + $a % 12),
        sprintf('2026-%02d-%02d 09:%02d:00', 1 + $a % 12, 1 + $a, $a),
        $a === 23 ? 0 : 1,
        $a === 21 ? password_hash('secret', PASSWORD_DEFAULT) : null,
        $a === 22 ? 1 : 0,
        $a,
    ]);
    $albumId = (int) $db->lastInsertId();
    $albumCategory->execute([$albumId, $categories[$a % count($categories)]]);
    $albumTag->execute([$albumId, $tags[$a % 10]]);
    $albumTag->execute([$albumId, $tags[($a + 3) % 10]]);
    for ($i = 0; $i < 20; $i++) {
        [$w, $h] = $i % 3 === 0 ? [4000, 6000] : [6000, 4000];
        $image->execute([
            $albumId, "/storage/originals/a{$a}_{$i}.jpg", hash('sha1', "$a-$i"), $w, $h, 'image/jpeg',
            $i % 2 === 0 ? "$place, frame " . ($i + 1) : null,
            $i % 4 === 0 ? "Morning in $place." : null,
            [100, 200, 400, 800][$i % 4], [1.8, 2.8, 5.6, 8.0][$i % 4], ['1/125', '1/250', '1/60', '1/500'][$i % 4],
            [35, 50, 28, 85][$i % 4], $cameras[$a % 4], null, $a % 4 === 0 ? 'analog' : 'digital', $i,
        ]);
        $imageId = (int) $db->lastInsertId();
        foreach ($breakpoints as $name => $target) {
            $vw = $w >= $h ? $target : (int) round($target * $w / $h);
            $vh = (int) round($vw * $h / $w);
            foreach (['avif', 'webp', 'jpg'] as $format) {
                $variant->execute([$imageId, $name, $format, "/media/{$imageId}_{$name}.{$format}", $vw, $vh, $vw * $vh / 8]);
            }
        }
        $variant->execute([$imageId, 'blur', 'jpg', "/media/{$imageId}_blur.jpg", 40, (int) round(40 * $h / $w), 900]);
        if ($i === 0) {
            $cover->execute([$imageId, $albumId]);
        }
    }
}
$db->commit();
$env = $sandbox->root . "/.env";
file_put_contents($env, preg_replace("/^APP_URL=.*$/m", "APP_URL=\"http://cimaise.test\"", (string) file_get_contents($env)));
echo $sandbox->root, "\n";
