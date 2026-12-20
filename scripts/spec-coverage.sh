#!/bin/sh
# Every requirement ID in docs/SPEC.md must be referenced by at least one `// SPEC: ID` comment.
cd "$(dirname "$0")/.."
ids=$(grep -oE '^- \*\*[A-Z]+-[0-9]+\*\*' docs/SPEC.md | grep -oE '[A-Z]+-[0-9]+' | sort -u)
refs=$(grep -rhoE 'SPEC: [A-Z]+-[0-9]+' crates skeleton bench/cimaise/rust/src bench/example-project/rust/src --include=*.rs | cut -d' ' -f2 | sort -u)
missing=$(printf '%s\n' "$ids" | while read -r id; do printf '%s\n' "$refs" | grep -qx "$id" || echo "$id"; done)
if [ -n "$missing" ]; then
  echo "Uncovered SPEC IDs:"; echo "$missing"; exit 1
fi
echo "All $(printf '%s\n' "$ids" | wc -l | tr -d ' ') SPEC IDs are covered."
