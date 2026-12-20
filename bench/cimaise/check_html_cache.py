"""Exercise the Rust HTML cache against the isolated benchmark fixture."""

import json
from pathlib import Path
import re
import sqlite3
import sys
import urllib.error
import urllib.request


def fetch(base, path, *, headers=None, method="GET"):
    request = urllib.request.Request(
        base + path, headers={"Host": "cimaise.test:80", **(headers or {})}, method=method
    )
    try:
        response = urllib.request.urlopen(request, timeout=15)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        return response.status, response.headers, response.read()


def nonce(headers, body):
    match = re.search(r"'nonce-([^']+)'", headers["Content-Security-Policy"])
    assert match, "missing CSP nonce"
    value = match.group(1).encode()
    assert b'nonce="' + value + b'"' in body, "CSP nonce does not match HTML"
    return value


def run(base, database, root):
    with sqlite3.connect(database) as db:
        row = db.execute("SELECT value FROM settings WHERE key = 'site.title'").fetchone()
        assert row is not None, "fixture lacks site.title"
        original_title = row[0]
        gates = db.execute(
            "SELECT slug FROM albums WHERE is_published = 1 AND "
            "(is_nsfw = 1 OR (password_hash IS NOT NULL AND password_hash <> ''))"
        ).fetchall()
        assert gates, "fixture lacks gated albums"

        for path in ("/", "/album/lisbon-2019"):
            first = fetch(base, path)
            second = fetch(base, path)
            assert first[0] == second[0] == 200
            assert first[1].get("X-Cimaise-Cache") == second[1].get("X-Cimaise-Cache") == "hit"
            first_nonce, second_nonce = nonce(first[1], first[2]), nonce(second[1], second[2])
            assert first_nonce != second_nonce, "CSP nonce reused"
            assert first[2].replace(first_nonce, second_nonce) == second[2], "cached body changed"
            assert not first[1].get("Set-Cookie")
            etag = first[1].get("ETag")
            assert etag and etag == second[1].get("ETag"), "missing or unstable ETag"
            status, _, body = fetch(base, path, headers={"If-None-Match": etag})
            assert status == 304 and not body, "cached ETag did not revalidate"
            assert not fetch(base, path, headers={"Cookie": "returning=1"})[1].get("X-Cimaise-Cache")
            assert not fetch(base, path + "?probe=1")[1].get("X-Cimaise-Cache")
            assert not fetch(base, path, method="HEAD")[1].get("X-Cimaise-Cache")

        for (slug,) in gates:
            for _ in range(2):
                _, headers, _ = fetch(base, "/album/" + slug)
                assert not headers.get("X-Cimaise-Cache"), "gated page cached"
                assert "no-store" in headers.get("Cache-Control", "")

        try:
            db.execute("UPDATE settings SET value = ? WHERE key = 'site.title'", (json.dumps("Cache invalidation probe"),))
            db.commit()
            status, headers, body = fetch(base, "/")
            assert status == 200 and not headers.get("X-Cimaise-Cache"), "database change did not invalidate cache"
            assert b"Cache invalidation probe" in body, "updated content missing"
            assert fetch(base, "/")[1].get("X-Cimaise-Cache") == "hit"
        finally:
            db.execute("UPDATE settings SET value = ? WHERE key = 'site.title'", (original_title,))
            db.commit()
        status, headers, body = fetch(base, "/")
        assert status == 200 and not headers.get("X-Cimaise-Cache"), "restored data did not invalidate cache"
        assert b"Cache invalidation probe" not in body

    jobs = Path(root) / "storage" / "image-jobs"
    jobs.mkdir(parents=True, exist_ok=True)
    assert not any(re.fullmatch(r"\d+\.job", p.name) for p in jobs.iterdir()), "fixture has pending jobs"
    revision = jobs / "revision"
    original_revision = revision.read_bytes() if revision.exists() else None
    marker = b"1234567890abcdef1234567890abcdef"
    if original_revision is not None and original_revision.strip() == marker:
        marker = b"abcdef1234567890abcdef1234567890"
    try:
        revision.write_bytes(marker)
        status, headers, body = fetch(base, "/")
        assert status == 200 and not headers.get("X-Cimaise-Cache"), "revision did not invalidate cache"
        assert marker in body, "updated revision missing"
        assert fetch(base, "/")[1].get("X-Cimaise-Cache") == "hit"
    finally:
        if original_revision is None:
            revision.unlink()
        else:
            revision.write_bytes(original_revision)
    assert not fetch(base, "/")[1].get("X-Cimaise-Cache"), "restored revision did not invalidate cache"
    assert fetch(base, "/")[1].get("X-Cimaise-Cache") == "hit"
    job = jobs / "999999999999999999.job"
    with job.open("x"):
        pass
    try:
        assert not fetch(base, "/")[1].get("X-Cimaise-Cache"), "pending job did not invalidate cache"
        assert fetch(base, "/")[1].get("X-Cimaise-Cache") == "hit"
    finally:
        job.unlink()
    assert not fetch(base, "/")[1].get("X-Cimaise-Cache"), "completed job did not invalidate cache"
    print("HTML cache: nonce, ETag, bypass, gates, SQLite and image-generation invalidation verified")


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2], sys.argv[3])
