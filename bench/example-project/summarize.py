"""Summarize simultaneous single-session oha workers; reject any failed requests."""
import json
import re
import statistics
import sys
from pathlib import Path

out = Path(sys.argv[1])
results = {}
for path in out.glob("*.json"):
    match = re.fullmatch(r"(rust|php)-(.+)-c(\d+)-(\d+)\.json", path.name)
    if not match:
        continue
    stack, scenario, concurrency, _ = match.groups()
    result = json.loads(path.read_text())
    codes = result.get("statusCodeDistribution", {})
    if not codes or any(code != "200" and count for code, count in codes.items()) or result.get("errorDistribution"):
        raise SystemExit(f"Failed requests in {path}: {codes}, {result.get('errorDistribution')}")
    results.setdefault((stack, scenario, int(concurrency)), []).append(result)

print("| Scenario | Sessions | Rust req/s | PHP req/s | Rust / PHP | Rust p50 / max p99 ms | PHP p50 / max p99 ms |")
print("|---|---:|---:|---:|---:|---:|---:|")
for scenario, concurrency in sorted({(name, c) for _, name, c in results}, key=lambda x: (x[1], x[0])):
    def summary(stack):
        workers = results[(stack, scenario, concurrency)]
        if len(workers) != concurrency:
            raise SystemExit(f"Expected {concurrency} workers for {stack} {scenario}, got {len(workers)}")
        rate = sum(w["summary"]["requestsPerSec"] for w in workers)
        p50 = statistics.median(w["latencyPercentiles"]["p50"] for w in workers) * 1000
        p99 = max(w["latencyPercentiles"]["p99"] for w in workers) * 1000
        return rate, p50, p99

    r, p = summary("rust"), summary("php")
    print(f"| {scenario} | {concurrency} | {r[0]:,.0f} | {p[0]:,.0f} | {r[0]/p[0]:.2f} | "
          f"{r[1]:.2f} / {r[2]:.2f} | {p[1]:.2f} / {p[2]:.2f} |")
