"""Stateful parity flows: the same request sequence against the Rust and the
PHP stack, each with its own cookie jar and CSRF token; every normalized
response must match. Usage: flow.py <rust url> <php url> <diff dir> [flow...]"""
import http.client
import os
import re
import sys
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from normalize import normalize  # noqa: E402

ADMIN = {"email": "admin@bench.test", "password": "Bench-Test-123!"}


class Client:
    def __init__(self, base):
        u = urllib.parse.urlsplit(base)
        self.host, self.port = u.hostname, u.port
        self.cookies = {}
        self.csrf = ""

    def request(self, method, path, form=None, headers=None):
        conn = http.client.HTTPConnection(self.host, self.port, timeout=30)
        h = {"Host": "cimaise.test:80", **(headers or {})}
        if self.cookies:
            h["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        body = None
        if form is not None:
            form = {k: (self.csrf if v is CSRF else v) for k, v in form.items()}
            body = urllib.parse.urlencode(form)
            h["Content-Type"] = "application/x-www-form-urlencoded"
        conn.request(method, path, body=body, headers=h)
        r = conn.getresponse()
        data = r.read()
        raw_headers = []
        for name, value in r.getheaders():
            raw_headers.append(f"{name}: {value}")
            if name.lower() == "set-cookie":
                pair = value.split(";", 1)[0]
                k, _, v = pair.partition("=")
                if v in ("", "deleted") or "Max-Age=0" in value:
                    self.cookies.pop(k, None)
                else:
                    self.cookies[k] = v
            if name.lower() == "x-csrf-token":
                self.csrf = value
        m = re.search(rb'name="csrf" value="([0-9a-f]{64})"', data)
        if m:
            self.csrf = m.group(1).decode()
        m = re.search(rb'"token":"([0-9a-f]{64})"', data)
        if m:
            self.csrf = m.group(1).decode()
        head = f"HTTP/1.1 {r.status} {r.reason}\r\n" + "\r\n".join(raw_headers)
        return head.encode("latin-1") + b"\r\n\r\n" + data


CSRF = object()

FLOWS = {
    "errors": [
        ("GET", "/no-such-page", None, {}),
        ("GET", "/admin/no-such-page", None, {}),
        ("PUT", "/", None, {}),
        ("PUT", "/", None, {"Accept": "application/json"}),
        ("POST", "/album/oslo-2021/unlock", {"password": "x"}, {}),
        ("POST", "/album/oslo-2021/unlock", {"password": "x"}, {"Accept": "application/json"}),
    ],
    "login": [
        ("GET", "/login", None, {}),
        ("GET", "/admin/login", None, {}),
        ("GET", "/admin/csrf-token", None, {}),
        ("POST", "/admin/login", {"email": ADMIN["email"], "password": "wrong", "csrf": CSRF}, {}),
        ("POST", "/admin/login", {"email": ADMIN["email"], "password": "", "csrf": CSRF}, {}),
        ("POST", "/admin/login", {**ADMIN, "csrf": CSRF, "remember_me": "1"}, {}),
        ("GET", "/admin/login", None, {}),
        ("GET", "/admin/csrf-token", None, {}),
        ("GET", "/album/oslo-2021", None, {}),
        ("GET", "/album/naples-2021", None, {}),
        ("GET", "/", None, {}),
        ("POST", "/admin/profile/update", {"first_name": "Suite", "last_name": "<b>", "email": ADMIN["email"], "csrf": CSRF}, {}),
        ("POST", "/admin/profile/password", {"current_password": "x", "new_password": "short", "confirm_password": "short", "csrf": CSRF}, {}),
        ("POST", "/admin/logout", {"csrf": CSRF}, {}),
        ("GET", "/admin/csrf-token", None, {}),
    ],
    "unlock": [
        ("GET", "/album/oslo-2021", None, {}),
        ("POST", "/album/oslo-2021/unlock", {"password": "wrong", "csrf": CSRF}, {}),
        ("GET", "/album/oslo-2021?error=1", None, {}),
        ("POST", "/album/oslo-2021/unlock", {"password": "secret", "csrf": CSRF}, {}),
        ("GET", "/album/oslo-2021", None, {}),
        ("GET", "/", None, {}),
    ],
    "nsfw": [
        ("GET", "/album/naples-2021", None, {}),
        ("POST", "/album/naples-2021/nsfw-confirm", {"csrf": CSRF}, {}),
        ("POST", "/album/naples-2021/nsfw-confirm", {"nsfw_confirmed": "1", "csrf": CSRF}, {}),
        ("GET", "/album/naples-2021", None, {}),
        ("POST", "/nsfw-global-confirm", {"csrf": CSRF}, {}),
        ("POST", "/nsfw-global-confirm", {"nsfw_confirmed": "1", "csrf": CSRF}, {}),
        ("GET", "/", None, {}),
    ],
}


def main():
    rust_url, php_url, diffdir, *names = sys.argv[1:]
    failures = 0
    for name in names or FLOWS:
        rust, php = Client(rust_url), Client(php_url)
        for i, (method, path, form, headers) in enumerate(FLOWS[name]):
            a = normalize(rust.request(method, path, form, headers))
            b = normalize(php.request(method, path, form, headers))
            if a != b:
                failures += 1
                print(f"{name}[{i}] {method} {path}: responses differ")
                base = os.path.join(diffdir, f"flow-{name}-{i}")
                open(base + ".rust", "wb").write(a)
                open(base + ".php", "wb").write(b)
        print(f"flow {name}: {len(FLOWS[name])} steps")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
