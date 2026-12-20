"""Prints bench/results as a Markdown table (Rust vs PHP per scenario)."""
import json, pathlib, sys

out = pathlib.Path(sys.argv[1])
env = json.loads((out / "env.json").read_text())

def load(stack, name):
    p = out / f"{stack}-{name}.json"
    if not p.exists():
        return None
    r = json.loads(p.read_text())
    codes = r.get("statusCodeDistribution", {})
    n = sum(codes.values())
    cpu = float((out / f"{stack}-{name}.cpu").read_text())
    return {
        "rps": r["summary"]["requestsPerSec"],
        "p50": r["latencyPercentiles"]["p50"] * 1000,
        "p99": r["latencyPercentiles"]["p99"] * 1000,
        "cpu_us": cpu / n * 1e6,
        "errors": n - sum(v for k, v in codes.items() if k.startswith("2")) + sum(r.get("errorDistribution", {}).values()),
    }

names = sorted({p.stem.split("-", 1)[1] for p in out.glob("rust-*.json")}, key=lambda n: (int(n.rsplit("-c", 1)[1]), n))
print(f"{env['cpu']}, {env['cores']} cores · PHP {env['php']} (nginx + PHP-FPM, OPcache, JIT {env['jit']}, {env['fpm_children']} workers, Unix socket) · {env['duration']} per run\n")
print("| Scenario | Conns | Rust req/s | PHP req/s | Rust ÷ PHP | Rust p50 / p99 ms | PHP p50 / p99 ms | Server CPU µs/req Rust / PHP | CPU ratio |")
print("|---|---:|---:|---:|---:|---:|---:|---:|---:|")
for n in names:
    scenario, c = n.rsplit("-c", 1)
    r, p = load("rust", n), load("php", n)
    if not (r and p):
        continue
    if r["errors"] or p["errors"]:
        print(f"<!-- errors: rust {r['errors']}, php {p['errors']} -->")
    print(f"| {scenario} | {c} | {r['rps']:,.0f} | {p['rps']:,.0f} | {r['rps'] / p['rps']:.1f}× "
          f"| {r['p50']:.3f} / {r['p99']:.3f} | {p['p50']:.3f} / {p['p99']:.3f} "
          f"| {r['cpu_us']:.1f} / {p['cpu_us']:.1f} | {p['cpu_us'] / r['cpu_us']:.1f}× |")
for c in sorted({int(p.stem.rsplit("-c", 1)[1]) for p in out.glob("hyper-*.json")}):
    h = load("hyper", f"plaintext-c{c}")
    print(f"\nCeiling (bare hyper, no framework) c={c}: {h['rps']:,.0f} req/s, {h['cpu_us']:.1f} µs CPU/req")
mb = lambda kb: kb / 1024
print(f"\nMemory after the run (RSS): Rust {mb(env['rust_rss_kb']):.1f} MB · "
      f"PHP-FPM {mb(env['php_fpm_rss_kb']):.1f} MB + nginx {mb(env['nginx_rss_kb']):.1f} MB")
