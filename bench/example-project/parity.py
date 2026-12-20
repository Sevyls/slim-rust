#!/usr/bin/env python3
"""Replay a scripted session against two independently seeded benchmark databases.

JSON bodies must match byte for byte. HTML is compared after collapsing whitespace. Headers that
legitimately differ (Date, Server, Content-Length, ...) are ignored; session ids are masked.

The caller must start both apps on fresh isolated databases (see run.sh).
"""
import itertools, json, os, re, sys, urllib.error, urllib.request

APPS = {"php": os.environ.get("PHP_URL", "http://127.0.0.1:18092"),
        "rust": os.environ.get("RUST_URL", "http://127.0.0.1:18091")}
IGNORED = {"date", "server", "x-powered-by", "content-length", "transfer-encoding", "connection", "keep-alive"}
JSON_HDR = {"Content-Type": "application/json", "Accept": "application/json"}
HTML_HDR = {"Accept": "text/html"}


def login(email, password="12345678"):
    return [("POST", "/login", {"Content-Type": "application/x-www-form-urlencoded"}, f"email={email}&password={password}")]


def j(method, path, body=None):
    return (method, path, JSON_HDR, None if body is None else json.dumps(body))


def page(path):
    return ("GET", path, HTML_HDR, None)


STEPS = [
    page("/login"),
    page("/login?redirect=/clients/list"),
    page("/clients/list"),  # not logged in → redirect with flash
    j("GET", "/clients"),  # not logged in, JSON → 401
    *login("admin@user.com", "wrong-password"),
    *login("admin@user.com"),
    page("/"),
    page("/clients/list"),
    j("GET", "/clients"),
    j("GET", "/clients?user=1"),
    j("GET", "/clients?user="),
    j("GET", "/clients?status=1"),
    j("GET", "/clients?status[]=1&status[]=2"),
    j("GET", "/clients?deleted=1"),
    j("GET", "/clients?name=a"),
    j("GET", "/clients?name=foo%20bar"),
    j("GET", "/clients?user=abc"),
    j("GET", "/clients?saveFilter=1&filterIds[]=unassigned&filterIds[]=status_1&user=&status=1"),
    page("/clients/list"),
    j("GET", "/clients/dropdown-options"),
    page("/clients/1"),
    page("/clients/2"),
    page("/clients/999"),
    j("GET", "/notes?client_id=1"),
    j("GET", "/notes?client_id=2"),
    j("GET", "/notes?most-recent=10"),
    j("GET", "/notes?user=2"),
    j("GET", "/notes?client_id=abc"),
    ("GET", "/notes/1", HTML_HDR, None),
    ("GET", "/notes/9999", HTML_HDR, None),
    page("/users/list"),
    j("GET", "/users"),
    page("/users/2"),
    page("/profile"),
    j("GET", "/users/dropdown-options"),
    j("GET", "/users/activity?user=1"),
    j("GET", "/users/activity?user[]=1&user[]=2&filterIds[]=user_2"),
    page("/"),
    j("PUT", "/clients/1", {"first_name": "Bob"}),
    j("PUT", "/clients/1", {"first_name": "x", "email": "nope", "birthdate": "2999-01-01"}),
    j("PUT", "/clients/1", {"client_status_id": "2", "user_id": "3", "birthdate": "1990-05-04"}),
    j("PUT", "/clients/1", {"bogus": "1"}),
    j("POST", "/clients", {"first_name": "New", "last_name": "Client", "birthdate": "", "location": "", "phone": "",
                           "email": "new@client.com", "client_status_id": "1", "user_id": "2", "sex": "F", "message": "Main note text"}),
    j("POST", "/clients", {"first_name": "N"}),
    page("/clients/11"),
    j("POST", "/notes", {"message": "A brand new note", "client_id": "1", "is_main": "0"}),
    j("POST", "/notes", {"message": "abc", "client_id": "1", "is_main": "0"}),
    j("PUT", "/notes/22", {"message": "Edited note text", "hidden": 1}),
    j("PUT", "/notes/22", {}),
    j("DELETE", "/notes/22"),
    j("DELETE", "/notes/1"),
    j("DELETE", "/clients/2"),
    page("/clients/list"),
    j("PUT", "/clients/2", {"deleted_at": None}),
    j("PUT", "/dashboard-toggle-panel", {"panelIds": '["user-activity-panel","new-notes-panel"]'}),
    j("PUT", "/dashboard-toggle-panel", {"wrong": "1"}),
    page("/"),
    j("PUT", "/users/2", {"first_name": "Managing"}),
    j("PUT", "/users/2", {"first_name": "M"}),
    j("POST", "/users", {"first_name": "Neo", "last_name": "User", "email": "neo@user.com", "status": "unverified",
                         "user_role_id": "4", "password": "12345678", "password2": "12345678", "language": "en_US"}),
    j("GET", "/translate?strings[]=Required&strings[]=Cancel"),
    j("GET", "/translate"),
    j("GET", "/nope"),
    page("/nope"),
    ("POST", "/clients/1", JSON_HDR, "{}"),
    ("OPTIONS", "/api/clients", {}, None),
    j("POST", "/api/clients", {"first_name": "Api", "last_name": "Client", "birthdate": "", "location": "", "phone": "", "email": ""}),
    ("GET", "/hello/world", {}, None),
    ("GET", "/logout", HTML_HDR, None),
    page("/login"),
    # Advisor: hidden notes, fewer privileges.
    *login("advisor@user.com"),
    page("/"),
    page("/clients/1"),
    j("GET", "/clients"),
    j("GET", "/clients?deleted=1"),
    j("GET", "/clients/dropdown-options"),
    j("GET", "/notes?client_id=1"),
    page("/users/1"),
    j("DELETE", "/clients/3"),
    ("GET", "/logout", HTML_HDR, None),
    # Newcomer in German.
    *login("newcomer@user.com"),
    j("PUT", "/users/4", {"language": "de_CH"}),
    page("/"),
    page("/clients/1"),
    j("GET", "/clients"),
    j("GET", "/clients?deleted=1"),
    j("GET", "/notes?most-recent=10"),
    j("GET", "/clients/dropdown-options"),
    page("/profile"),
    page("/users/list"),
    page("/nope"),
    j("PUT", "/clients/1", {"client_status_id": "1"}),
    ("GET", "/logout", HTML_HDR, None),
    # Password reset request (null mailer, email_log entry).
    ("POST", "/password-forgotten", {"Content-Type": "application/x-www-form-urlencoded"}, "email=advisor@user.com"),
    page("/reset-password?token=abc&id=1"),
    page("/reset-password"),
    # A role change must take effect on the next request, not the next session.
    *login("admin@user.com"),
    j("GET", "/clients"),
    j("PUT", "/users/1", {"user_role_id": "4"}),
    j("GET", "/clients"),
]


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


OPENER = urllib.request.build_opener(NoRedirect)


def run(base):
    cookie, out = None, []
    for method, path, headers, body in STEPS:
        h = dict(headers)
        if cookie:
            h["Cookie"] = cookie
        req = urllib.request.Request(base + path, data=body.encode() if body is not None else None, method=method, headers=h)
        try:
            res = OPENER.open(req)
        except urllib.error.HTTPError as e:
            res = e
        raw = res.read().decode("utf-8", "replace")
        hdrs = []
        for k, v in res.headers.items():
            k = k.lower()
            if k in IGNORED:
                continue
            if k == "set-cookie":
                cookie = v.split(";")[0]
                v = re.sub(r"=[0-9a-f]{32}", "=<sid>", v)
                v = re.sub(r"expires=[^;]+", "expires=<t>", v)
            hdrs.append(f"{k}: {v}")
        out.append({"req": f"{method} {path}", "status": res.status, "headers": sorted(hdrs), "body": raw})
    return out


def mask_now(s):
    """Timestamps written during the run (login, created_at) differ by the run's offset."""
    import datetime
    today = datetime.date.today().isoformat()
    return re.sub(today + r" \d\d:\d\d:\d\d", today + " <time>", s)


def norm_html(s):
    s = re.sub(r"\s+", " ", s)
    return re.sub(r">\s+<", "><", s).strip()


def norm_activity(s):
    """Only ties in the source query's datetime ordering are unspecified."""
    data = json.loads(s)
    if isinstance(data, dict):
        for day, entries in data.items():
            groups = itertools.groupby(entries, key=lambda row: row["datetime"]["date"])
            data[day] = [row for _, group in groups for row in sorted(group, key=lambda row: row["id"])]
    return json.dumps(data, ensure_ascii=False, separators=(",", ":"))


def main():
    if os.environ.get("BENCH_ISOLATED") != "1":
        sys.exit("Run through run.sh with fresh isolated databases; this script performs writes.")
    results = {}
    for name, base in APPS.items():
        results[name] = run(base)
    fails = 0
    for i, (p, r) in enumerate(zip(results["php"], results["rust"])):
        diffs = []
        if p["status"] != r["status"]:
            diffs.append(f"status {p['status']} != {r['status']}")
        if p["headers"] != r["headers"]:
            diffs.append(f"headers\n  php:  {p['headers']}\n  rust: {r['headers']}")
        is_json = any(h.startswith("content-type: application/json") for h in p["headers"])
        pb, rb = p["body"], r["body"]
        if is_json and p["status"] == r["status"] == 200 and p["req"].startswith("GET /users/activity?"):
            pb, rb = norm_activity(pb), norm_activity(rb)
        pb, rb = mask_now(pb), mask_now(rb)
        if not is_json:
            pb, rb = norm_html(pb), norm_html(rb)
        if pb != rb:
            k = next((k for k in range(min(len(pb), len(rb))) if pb[k] != rb[k]), min(len(pb), len(rb)))
            diffs.append(f"body at {k}\n  php:  …{pb[max(0, k - 80):k + 160]!r}\n  rust: …{rb[max(0, k - 80):k + 160]!r}")
        if diffs:
            fails += 1
            print(f"✗ {i:3} {p['req']}\n  " + "\n  ".join(diffs))
    for name, responses in results.items():
        before, update, after = responses[-3:]
        if before["status"] != 200 or update["status"] != 200 or after["status"] != 200:
            fails += 1
            print(f"✗ {name}: role-change sequence did not succeed")
            continue
        old_clients = json.loads(before["body"])["clients"]
        new_clients = json.loads(after["body"])["clients"]
        if (not old_clients or not new_clients
                or not all(c["assignedUserPrivilege"] == "CRUD" for c in old_clients)
                or not all(c["assignedUserPrivilege"] == "N" for c in new_clients)):
            fails += 1
            print(f"✗ {name}: role change did not alter client privileges on the next request")
    print(f"\n{len(STEPS) - fails}/{len(STEPS)} responses match after documented normalization")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
