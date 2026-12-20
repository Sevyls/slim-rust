<?php

declare(strict_types=1);

$reference = realpath($argv[1] ?? __DIR__ . '/php');
$binary = realpath($argv[2] ?? __DIR__ . '/rust/target/debug/cimaise-rust');
if ($reference === false || $binary === false || !is_executable($binary)) {
    throw new RuntimeException('Supply the PHP reference directory and the built Rust binary');
}

require $reference . '/tests/Support/AppSandbox.php';

function rustRequest(string $base, string $path): array
{
    $headers = [];
    $curl = curl_init($base . $path);
    curl_setopt_array($curl, [
        CURLOPT_RETURNTRANSFER => true,
        CURLOPT_TIMEOUT => 5,
        CURLOPT_HEADERFUNCTION => static function ($curl, string $line) use (&$headers): int {
            if (str_contains($line, ':')) {
                [$name, $value] = explode(':', $line, 2);
                $headers[strtolower(trim($name))] = trim($value);
            }
            return strlen($line);
        },
    ]);
    $body = curl_exec($curl);
    if ($body === false) {
        throw new RuntimeException('Rust request failed: ' . curl_error($curl));
    }
    return [
        'status' => (int) curl_getinfo($curl, CURLINFO_RESPONSE_CODE),
        'headers' => $headers,
        'body' => $body,
    ];
}

$sandbox = AppSandbox::create();
$server = null;
try {
    $sandbox->startServer(['APP_TIMEZONE' => 'UTC']);
    $sandbox->installThroughWizard('admin@parity.test', 'Parity-Test-123!', 'Parity Test');
    $marker = $sandbox->root . '/storage/image-jobs/revision';
    if (file_exists($marker) || !mkdir(dirname($marker), 0775, true)) {
        throw new RuntimeException('Could not create an empty revision fixture');
    }

    $socket = stream_socket_server('tcp://127.0.0.1:0', $errno, $error);
    if ($socket === false) {
        throw new RuntimeException("Cannot reserve a Rust port: $error");
    }
    $address = stream_socket_get_name($socket, false);
    fclose($socket);
    if ($address === false) {
        throw new RuntimeException('Cannot determine Rust port');
    }
    $env = getenv();
    $env['ADDR'] = $address;
    $env['CIMAISE_REVISION_FILE'] = $marker;
    $database = $sandbox->database();
    $setting = $database->prepare(
        'INSERT OR REPLACE INTO settings (`key`, `value`, `type`) VALUES (?, ?, ?)'
    );
    $setting->execute(['seo.site_title', json_encode('Café Portraits', JSON_THROW_ON_ERROR), 'string']);
    $setting->execute(['performance.dynamic_asset_max_age', '600', 'number']);
    $setting->execute(['home.gallery_per_album', '1', 'number']);
    $setting->execute(['seo.canonical_base_url', json_encode('https://example.test/portfolio', JSON_THROW_ON_ERROR), 'string']);
    $setting->execute(['site.title', json_encode('Café & Tours', JSON_THROW_ON_ERROR), 'string']);
    $database->exec("INSERT INTO categories (name, slug) VALUES ('Parity', 'parity')");
    $category = (int) $database->lastInsertId();
    $album = $database->prepare('INSERT INTO albums (title, slug, category_id, excerpt, published_at, is_published, password_hash, is_nsfw) VALUES (?, ?, ?, ?, ?, ?, ?, ?)');
    $album->execute(['Visible & <safe>', 'visible', $category, 'First & second', '2026-03-01 10:00:00', 1, null, 0]);
    $visibleId = (int) $database->lastInsertId();
    $album->execute(['No ]]> caption', 'fallback', $category, '', '2026-01-01 10:00:00', 1, null, 0]);
    $fallbackId = (int) $database->lastInsertId();
    $album->execute(['Empty ]]> title', 'empty', $category, '', '2025-01-01 10:00:00', 1, null, 0]);
    $album->execute(['Locked secret', 'locked', $category, '', '2026-04-01 10:00:00', 1, 'hash', 0]);
    $lockedId = (int) $database->lastInsertId();
    $album->execute(['NSFW secret', 'nsfw', $category, '', '2026-04-01 10:00:00', 1, null, 1]);
    $nsfwId = (int) $database->lastInsertId();
    $album->execute(['Draft secret', 'draft', $category, '', '2026-04-01 10:00:00', 0, null, 0]);
    $draftId = (int) $database->lastInsertId();
    $album->execute(['Homepage hidden', 'hidden', $category, '', '2025-02-01 10:00:00', 1, null, 0]);
    $hiddenId = (int) $database->lastInsertId();
    $setting->execute(['album.home_hidden.' . $hiddenId, 'false', 'boolean']);
    $image = $database->prepare('INSERT INTO images (album_id, original_path, file_hash, width, height, mime) VALUES (?, ?, ?, 640, 480, ?)');
    $variant = $database->prepare('INSERT INTO image_variants (image_id, variant, format, path, width, height, size_bytes) VALUES (?, ?, ?, ?, 320, 240, 1)');
    $imageIds = [];
    foreach ([$visibleId, $fallbackId, $lockedId, $nsfwId, $draftId, $hiddenId] as $id) {
        $image->execute([$id, '/storage/originals/private.jpg', 'parity-' . $id, 'image/jpeg']);
        $imageId = (int) $database->lastInsertId();
        $imageIds[$id] = $imageId;
        $variant->execute([$imageId, 'sm', 'jpg', '/media/' . $id . '_sm.jpg']);
        if ($id === $visibleId) {
            $database->prepare('UPDATE albums SET cover_image_id = ? WHERE id = ?')->execute([$imageId, $id]);
        }
    }
    $variant->execute([$imageIds[$visibleId], 'md', 'webp', '/media/visible.webp']);
    $variant->execute([$imageIds[$visibleId], 'blur', 'jpg', '/media/blur.jpg']);
    $variant->execute([$imageIds[$visibleId], 'xl', 'jpg', '/storage/originals/private-variant.jpg']);
    $image->execute([$visibleId, '/storage/originals/second.jpg', 'parity-second', 'image/jpeg']);
    $secondImageId = (int) $database->lastInsertId();
    $database->prepare('UPDATE images SET sort_order = 1, alt_text = ? WHERE id = ?')->execute(['0', $secondImageId]);
    $database->prepare('INSERT INTO image_variants (image_id, variant, format, path, width, height, size_bytes) VALUES (?, ?, ?, ?, 0, 0, 1)')
        ->execute([$secondImageId, 'sm', 'webp', '/media/zero.webp']);
    $album = $image = $variant = null;
    $setting = null;
    $database = null;
    $rustDatabase = $sandbox->root . '/rust.sqlite';
    if (!copy($sandbox->root . '/database/database.sqlite', $rustDatabase)) {
        throw new RuntimeException('Cannot copy the isolated SQLite fixture');
    }
    $env['CIMAISE_DATABASE'] = $rustDatabase;
    $env['CIMAISE_PUBLIC_DIR'] = $sandbox->root . '/public';
    $env['CIMAISE_BASE_PATH'] = '';
    $env['APP_TIMEZONE'] = 'UTC';
    $log = $sandbox->root . '/rust-server.log';
    $server = proc_open([$binary], [
        0 => ['file', '/dev/null', 'r'],
        1 => ['file', $log, 'a'],
        2 => ['file', $log, 'a'],
    ], $pipes, $sandbox->root, $env);
    if (!is_resource($server)) {
        throw new RuntimeException('Cannot start Rust server');
    }
    $deadline = microtime(true) + 10;
    do {
        if (!proc_get_status($server)['running']) {
            throw new RuntimeException('Rust server exited: ' . file_get_contents($log));
        }
        $probe = @stream_socket_client('tcp://' . $address, $errno, $error, 0.1);
        if ($probe !== false) {
            fclose($probe);
            break;
        }
        usleep(100000);
    } while (microtime(true) < $deadline);
    if ($probe === false) {
        throw new RuntimeException('Rust server did not start: ' . file_get_contents($log));
    }

    $cases = [
        'missing' => null,
        'valid' => '0123456789abcdef0123456789abcdef',
        'PHP-trimmed' => "\0\t0123456789abcdef0123456789abcdef\r\n",
        'form-feed' => "\x0c0123456789abcdef0123456789abcdef",
        'uppercase' => '0123456789ABCDEF0123456789abcdef',
        'invalid-utf8' => str_repeat("\xff", 32),
    ];
    $failures = [];
    foreach ($cases as $name => $contents) {
        if ($contents !== null && file_put_contents($marker, $contents) === false) {
            throw new RuntimeException("Cannot write $name fixture");
        }
        $php = $sandbox->request('/api/image-generation-revision');
        $rust = rustRequest('http://' . $address, '/api/image-generation-revision');
        foreach (['status', 'body'] as $field) {
            if ($php[$field] !== $rust[$field]) {
                $failures[] = "$name: $field differs: " . var_export([$php[$field], $rust[$field]], true);
            }
        }
        foreach (['content-type', 'cache-control'] as $header) {
            if (!isset($php['headers'][$header], $rust['headers'][$header])
                || $php['headers'][$header] !== $rust['headers'][$header]) {
                $failures[] = "$name: $header differs: " . var_export([$php['headers'][$header] ?? null, $rust['headers'][$header] ?? null], true);
            }
        }
        echo "$name: compared\n";
    }
    foreach (['manifest-cold-cache', 'manifest-warm-cache'] as $name) {
        $php = $sandbox->request('/site.webmanifest');
        $rust = rustRequest('http://' . $address, '/site.webmanifest');
        foreach (['status', 'body'] as $field) {
            if ($php[$field] !== $rust[$field]) {
                $failures[] = "$name: $field differs: " . var_export([$php[$field], $rust[$field]], true);
            }
        }
        foreach (['content-type', 'cache-control', 'pragma'] as $header) {
            if (!isset($php['headers'][$header], $rust['headers'][$header])
                || $php['headers'][$header] !== $rust['headers'][$header]) {
                $failures[] = "$name: $header differs: " . var_export([$php['headers'][$header] ?? null, $rust['headers'][$header] ?? null], true);
            }
        }
        $phpExpires = strtotime($php['headers']['expires'] ?? '');
        $rustExpires = strtotime($rust['headers']['expires'] ?? '');
        if ($phpExpires === false || $rustExpires === false || abs($phpExpires - $rustExpires) > 2) {
            $failures[] = "$name: expires differs";
        }
        echo "$name: compared\n";
    }
    $readCache = static function (PDO $db): string {
        $value = $db->query("SELECT value FROM settings WHERE `key` = 'pwa.existing_icons'")->fetchColumn();
        if (!is_string($value)) {
            throw new RuntimeException('Manifest did not persist its icon cache');
        }
        return $value;
    };
    if ($readCache($sandbox->database()) !== $readCache(new PDO('sqlite:' . $rustDatabase))) {
        $failures[] = 'manifest: persisted icon cache differs';
    }
    foreach (['/feed.xml', '/feed/atom'] as $path) {
        $php = $sandbox->request($path);
        $rust = rustRequest('http://' . $address, $path);
        foreach (['status', 'body'] as $field) {
            if ($php[$field] !== $rust[$field]) {
                $failures[] = "$path: $field differs: " . var_export([$php[$field], $rust[$field]], true);
            }
        }
        foreach (['content-type', 'cache-control'] as $header) {
            if (!isset($php['headers'][$header], $rust['headers'][$header])
                || $php['headers'][$header] !== $rust['headers'][$header]) {
                $failures[] = "$path: $header differs: " . var_export([$php['headers'][$header] ?? null, $rust['headers'][$header] ?? null], true);
            }
        }
        if (str_contains($php['body'], 'secret') || str_contains($rust['body'], 'secret')) {
            $failures[] = "$path: private album appeared in feed";
        }
        echo "$path: compared\n";
    }
    $galleryCases = [
        '/api/home/gallery?mode=masonry&limit=1',
        '/api/home/gallery?mode=masonry&limit=4',
        '/api/home/gallery?mode=masonry&limit=2&exclude=' . $imageIds[$visibleId],
        '/api/home/gallery?mode=masonry&limit=2&exclude=' . $imageIds[$visibleId] . ',' . $imageIds[$fallbackId],
        '/api/home/gallery?mode=masonry&limit=1&exclude=' . $imageIds[$visibleId],
    ];
    foreach ($galleryCases as $path) {
        $php = $sandbox->request($path);
        $rust = rustRequest('http://' . $address, $path);
        foreach (['status', 'body'] as $field) {
            if ($php[$field] !== $rust[$field]) {
                $failures[] = "$path: $field differs: " . var_export([$php[$field], $rust[$field]], true);
            }
        }
        foreach (['content-type', 'cache-control', 'vary'] as $header) {
            if (($php['headers'][$header] ?? null) !== ($rust['headers'][$header] ?? null)) {
                $failures[] = "$path: $header differs: " . var_export([$php['headers'][$header] ?? null, $rust['headers'][$header] ?? null], true);
            }
        }
        foreach ([$php['body'], $rust['body']] as $body) {
            if (str_contains($body, 'secret') || str_contains($body, 'storage') || str_contains($body, 'hidden')) {
                $failures[] = "$path: non-public album or storage path appeared";
            }
        }
        echo "$path: compared\n";
    }
    $diverseCases = [
        '/api/home/gallery?limit=20',
        '/api/home/gallery?limit=20&exclude=' . $imageIds[$visibleId],
        '/api/home/gallery?limit=20&exclude=' . $imageIds[$visibleId] . ',' . $imageIds[$fallbackId],
        '/api/home/gallery?limit=1&excludeAlbums=' . $fallbackId,
    ];
    $normalizeGallery = static function (string $body): array {
        $data = json_decode($body, true, flags: JSON_THROW_ON_ERROR);
        usort($data['images'], static fn (array $a, array $b): int => $a['id'] <=> $b['id']);
        sort($data['newAlbumIds']);
        return $data;
    };
    foreach ($diverseCases as $path) {
        $php = $sandbox->request($path);
        $rust = rustRequest('http://' . $address, $path);
        if ($php['status'] !== 200 || $rust['status'] !== 200 ||
            $normalizeGallery($php['body']) !== $normalizeGallery($rust['body'])) {
            $failures[] = "$path: normalized gallery differs: " . var_export([$php, $rust], true);
        }
        echo "$path: compared (random order normalized)\n";
    }
    if ($failures !== []) {
        throw new RuntimeException("Parity differences:\n" . implode("\n", $failures));
    }
    echo (count($cases) + 4 + count($galleryCases) + count($diverseCases)) . " cases matched\n";
} finally {
    if (is_resource($server)) {
        proc_terminate($server);
        proc_close($server);
    }
    $sandbox->destroy();
}
