#!/bin/zsh
# Creates a small, repeatable workspace for trying the app without touching real repos:
#   <dir>/demo   a project on a feature branch, behind main, with uncommitted changes and a local "remote"
#                that also holds two colleagues' branches
#   scripts/fixture.sh <dir>     (the folder is replaced if it exists)
#   scripts/fixture.sh <dir> merge   (or INITD_FIXTURE=merge): the same, plus a branch, fix/cart-tax, that conflicts
#                with the current one in src/cart.ts, ready for `-open mergestart:fix/cart-tax` (the usual uncommitted
#                edit to src/cart.ts is left out, so git can merge)
set -e
[ -n "$1" ] || { echo "usage: scripts/fixture.sh <dir> [merge]"; exit 2; }
ws=$1
variant=${2:-$INITD_FIXTURE}
case "$ws" in /|"$HOME"|"$HOME/") echo "refusing to use $ws"; exit 2 ;; esac
rm -rf "$ws"; mkdir -p "$ws"; ws=$(cd "$ws" && pwd)

# --- pull requests ----------------------------------------------------------------------------------------
# What `-prFixture YES` shows instead of asking GitHub: a `gh api graphql` answer for the user "tess". Copied before
# any `cd`, while a relative path to this script still resolves.
cp "${0:a:h}/fixture-prs.json" "$ws/prs.json"
# The Pull Requests tool window's other fixtures: the merged and closed lists, one pull request in full as
# `gh pr view --json` prints it (example-demo-12.json), and a recorded answer for ✦ Write with Claude (draft.json).
cp -R "${0:a:h}/fixtures/pull-requests" "$ws/pull-requests"
# The bar chart Claude reads in the image-read stream, taken from that recording, so the file it names exists.
chart=$(grep -o '"data":"[^"]*"' "${0:a:h}/fixtures/stream/image-read.jsonl" | head -1 | cut -d'"' -f4)

as() { # as <name> <git arguments…>: commit as that person, at a fixed moment so runs are identical
  local who=$1; shift
  GIT_AUTHOR_NAME=$who GIT_AUTHOR_EMAIL="${who:l}@example.com" GIT_COMMITTER_NAME=$who GIT_COMMITTER_EMAIL="${who:l}@example.com" \
  GIT_AUTHOR_DATE="2026-11-20T09:00:00" GIT_COMMITTER_DATE="2026-11-20T09:00:00" git "$@"
}

# --- demo -----------------------------------------------------------------------------------------------
mkdir -p "$ws/demo"/{scripts,src/components,src/styles,config,docs,tests}; cd "$ws/demo"
git init -q -b main; git config user.name Tess; git config user.email tess@example.com
cat > README.md <<'EOF'
# demo

A small shop back end used to try things out.

## Run it

1. `make dev`
2. Open http://localhost:8000

| Station | Port | Owner |
| ------- | ---- | ----- |
| cart    | 8000 | Aiko  |
| billing | 8001 | Jonas |
EOF
cat > scripts/seed_db.py <<'EOF'
"""Fill the local database with sample orders."""
import argparse

parser = argparse.ArgumentParser(description="Seed the local database with sample orders.")
parser.add_argument("customer", help="customer id to seed")
parser.add_argument("--region", choices=["eu", "us", "apac"], default="eu", help="where the orders ship")
parser.add_argument("--orders", type=int, default=20, help="how many orders to create")
parser.add_argument("--dry-run", action="store_true", help="print what would happen, write nothing")
args = parser.parse_args()
print(f"seeded {args.orders} orders for {args.customer} in {args.region} (dry run: {args.dry_run})")
EOF
# Like a real server it keeps running until stopped, so a running script can be pictured; the hour bounds a stray one.
print '#!/bin/sh\n# Start the local server.\necho "Serving on http://localhost:8000"\nexec sleep 3600' > scripts/serve.sh; chmod +x scripts/serve.sh
# A check that fails the way real tools do, naming real files at real lines: the Run window's links, the Problems
# tool window and the editor's error marks are tried on it (`-open "run:scripts/check.sh"`).
cat > scripts/check.sh <<'EOF'
#!/bin/sh
# Type-check, lint and test the shop, as CI prints it.
echo "\$ tsc --noEmit"
echo "src/cart.ts(2,10): error TS2339: Property 'round' does not exist on type 'Math'."
echo "src/components/Cart.tsx:4:9 - warning TS6133: 'total' is declared but its value is never read."
echo "\$ swiftc -typecheck mac/Totals.swift"
echo "mac/Totals.swift:1:6: warning: function 'lineTotal' is never used"
echo "\$ python scripts/seed_db.py acme"
echo "Traceback (most recent call last):"
echo '  File "scripts/seed_db.py", line 10, in <module>'
echo '    print(f"seeded {args.orders} orders for {args.customer}")'
echo "ZeroDivisionError: division by zero"
echo "\$ node src/index.js"
echo "TypeError: lineTotal is not a function"
echo "    at Object.<anonymous> (src/index.js:3:13)"
echo "    at Module._compile (node:internal/modules/cjs/loader:1554:14)"
echo "\$ pytest -q"
echo "E       assert 3 == 2"
echo "tests/test_seed.py:5: AssertionError"
echo "FAILED tests/test_seed.py::test_placeholder - assert 3 == 2"
echo "4 errors, 2 warnings: see docs/architecture.md"
exit 1
EOF
print 'export function lineTotal(price: number, quantity: number): number {\n  return Math.round(price * quantity * 100) / 100;\n}' > src/cart.ts
print 'import { lineTotal } from "../cart";\n\nexport function Cart({ items }: { items: { price: number; quantity: number }[] }) {\n  const total = items.reduce((sum, item) => sum + lineTotal(item.price, item.quantity), 0);\n  return <output>{total}</output>;\n}' > src/components/Cart.tsx
print ':root {\n  --ink: #1f1f1f;\n  --paper: #ffffff;\n  --accent: #d97757;\n}' > src/styles/tokens.css
print '{\n  "name": "demo",\n  "private": true,\n  "scripts": { "dev": "sh scripts/serve.sh", "test": "node --test" }\n}' > package.json
print 'dev:\n\tsh scripts/serve.sh\n\ntest:\n\tpython -m pytest -q' > Makefile
print 'port: 8000\nregion: eu\nfeatures:\n  rounding: per-item' > config/settings.yml
print "# Architecture\n\nRequests enter through \`src/cart.ts\`; totals are rounded per line." > docs/architecture.md
print 'from scripts import seed_db  # noqa: F401\n\n\ndef test_placeholder():\n    assert 1 + 1 == 2' > tests/test_seed.py
print "node_modules/\n__pycache__/\n.venv/" > .gitignore
# More file types, for the file-type icons: Swift, C/C++, SQL, HTML, JS, TOML, Docker, a licence, an env file,
# Claude's own folder with a skill, and a TwinCAT PLC project. Part of the first commit, so no other state changes.
mkdir -p .claude/skills/release mac native db web plc
print '{\n  "permissions": { "allow": ["Bash(make test)"] }\n}' > .claude/settings.json
print -- "---\nname: release\ndescription: Cut a release of the shop.\n---\n\nRun \`make test\`, then tag the commit." > .claude/skills/release/SKILL.md
print 'func lineTotal(price: Double, quantity: Int) -> Double {\n    (price * Double(quantity) * 100).rounded() / 100\n}' > mac/Totals.swift
print '#include "totals.h"\n\ndouble line_total(double price, int quantity) { return price * quantity; }' > native/totals.c
print 'double line_total(double price, int quantity);' > native/totals.h
print '#include <cmath>\n\ndouble round_cents(double value) { return std::round(value * 100) / 100; }' > native/round.cpp
print 'CREATE TABLE orders (id INTEGER PRIMARY KEY, customer TEXT, total NUMERIC);' > db/schema.sql
print '<!doctype html>\n<title>Shop</title>\n<script src="../src/index.js"></script>' > web/index.html
print 'import { lineTotal } from "./cart";\n\nconsole.log(lineTotal(2.5, 4));' > src/index.js
print '[project]\nname = "demo"\nversion = "0.1.0"\n\n[tool.ruff]\nline-length = 120' > pyproject.toml
print 'FROM python:3.12-slim\nCOPY . /app\nCMD ["make", "dev"]' > Dockerfile
print 'DATABASE_URL=sqlite:///shop.db' > .env.example
print 'MIT License\n\nCopyright (c) 2026 Tess' > LICENSE
print '<?xml version="1.0" encoding="utf-8"?>\n<TcSmProject><Project Name="Shop"/></TcSmProject>' > plc/Shop.tsproj
print '<?xml version="1.0" encoding="utf-8"?>\n<Project><PropertyGroup><Name>ShopPlc</Name></PropertyGroup></Project>' > plc/ShopPlc.plcproj
print '<?xml version="1.0" encoding="utf-8"?>\n<TcPlcObject Version="1.1.0.1">\n  <POU Name="MAIN">\n    <Declaration><![CDATA[PROGRAM MAIN\nVAR\n    fbConveyor : FB_Conveyor;\nEND_VAR]]></Declaration>\n    <Implementation><ST><![CDATA[fbConveyor(bEnable := GVL_IO.bStart);]]></ST></Implementation>\n  </POU>\n</TcPlcObject>' > plc/MAIN.TcPOU
print '<?xml version="1.0" encoding="utf-8"?>\n<TcPlcObject Version="1.1.0.1">\n  <GVL Name="GVL_IO">\n    <Declaration><![CDATA[VAR_GLOBAL\n    bStart AT %I* : BOOL;\nEND_VAR]]></Declaration>\n  </GVL>\n</TcPlcObject>' > plc/GVL_IO.TcGVL
print '<?xml version="1.0" encoding="utf-8"?>\n<TcPlcObject Version="1.1.0.1">\n  <DUT Name="ST_Order">\n    <Declaration><![CDATA[TYPE ST_Order :\nSTRUCT\n    nId : UDINT;\n    fTotal : LREAL;\nEND_STRUCT\nEND_TYPE]]></Declaration>\n  </DUT>\n</TcPlcObject>' > plc/ST_Order.TcDUT
print '<?xml version="1.0" encoding="utf-8"?>\n<TcPlcObject Version="1.1.0.1">\n  <Task Name="PlcTask" CycleTime="10000" Priority="20"/>\n</TcPlcObject>' > plc/PlcTask.TcTTO
print 'FUNCTION_BLOCK FB_Conveyor\nVAR_INPUT\n    bEnable : BOOL;\nEND_VAR\nVAR_OUTPUT\n    bRunning : BOOL;\nEND_VAR\n\nbRunning := bEnable;' > plc/FB_Conveyor.st
git add -A; as Tess commit -q -m "Start the shop back end"

git clone -q --bare . "$ws/demo-remote.git"; git remote add origin "$ws/demo-remote.git"; git fetch -q; git branch -q -u origin/main

# Colleagues' branches, and one more commit landing on main after you branched.
git switch -q -c fix/cart-rounding; print '// rounds each line, then sums' >> src/cart.ts
as Aiko commit -q -am "Round line totals per item instead of per order"; git push -q origin fix/cart-rounding
git switch -q main; git switch -q -c chore/ci-cache; mkdir -p .github/workflows
print 'on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/cache@v4' > .github/workflows/ci.yml
git add -A; as Jonas commit -q -m "Cache dependencies in CI to cut build time"; git push -q origin chore/ci-cache
git switch -q main; git branch -q -D fix/cart-rounding chore/ci-cache

git switch -q -c feat/readme-steps
print "\n## Seed data\n\n\`python scripts/seed_db.py acme --region eu\`" >> README.md
as Tess commit -q -am "Document how to seed data"; git push -q -u origin feat/readme-steps
print -- "- check the billing port" > notes.md; git add notes.md; as Tess commit -q -m "Add working notes"

git switch -q main; print 'timeout: 30' >> config/settings.yml
as Jonas commit -q -am "Add a request timeout"; git push -q origin main; git reset -q --hard HEAD~1; git fetch -q
git switch -q feat/readme-steps

# Things a reader needs to be tried on: a guide with front matter, links and an image; the repo's own instruction
# file; a long file; a binary file.
cat > docs/guide.md <<'EOF'
---
title: Working on the shop
owner: Aiko
---

# Working on the shop

Start with the [architecture](architecture.md), then read `src/cart.ts`.

![Request path](diagram.png)

- [ ] Run `make test` before every pull request
- [x] Keep the seed script idempotent

> Totals are rounded per line. See the [README](../README.md#run-it).

## Seed data

1. Start the server with `make dev`; it listens on http://localhost:8000.
2. Seed one region:
    - **eu** for the default shop
    - *us* when testing tax
        - nested twice, four spaces each
3. Check the totals.

```python
from scripts import seed_db

seed_db.run("acme", region="eu", orders=20)  # writes nothing with --dry-run
```

| Region | Orders | Rounding |
| :----- | -----: | :------: |
| eu     | 20     | per line |
| us     | 5      | per line |

---

See [the release skill](../.claude/skills/release/SKILL.md) or [a page that is not there](missing.md).
EOF
print "# demo\n\nA small shop back end.\n\n- Test: \`make test\`\n- Run: \`make dev\`\n- Totals are rounded per line, never per order." > CLAUDE.md
print -n "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" | base64 -d > docs/diagram.png
[ -n "$chart" ] && print -n "$chart" | base64 -d > docs/chart.png
# A picture big enough to see in the reader: a system icon as PNG (left out if this Mac lacks it).
sips -s format png -Z 512 /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericFolderIcon.icns --out docs/folder.png >/dev/null 2>&1 || true
mkdir -p data; print "order,customer,region,total" > data/orders.csv
for i in {1..4000}; do print "$i,acme-$((i % 37)),eu,$((i * 7 % 500)).00"; done >> data/orders.csv
# Code for the highlighter: a URL inside a string, a 3,000-line file, Swift, shell and a TwinCAT function block.
cat > src/api.ts <<'EOF'
import { lineTotal } from "./cart";

const label = "a #b";
const BASE = "http://localhost:8000"; // the local server

/** Loads the open orders for one region. */
export async function loadOrders(region: string): Promise<Order[]> {
  const res = await fetch("http://localhost:8000/orders") // load orders
  const rows: Order[] = await res.json();
  return rows.filter((row) => /^(eu|us)$/i.test(row.region) && row.total / 2 > 0);
}

type Order = { id: number; region: string; total: number };
export const summary = (orders: Order[]) => `${orders.length} orders, ${label}`;
EOF
{
  print 'import { lineTotal } from "./cart";\ntype Line = { price: number; quantity: number; note?: string };\n'
  for i in {1..333}; do cat <<EOF
/** Totals for batch $i. See http://localhost:8000/docs#batch-$i */
export function batchTotal$i(lines: Line[], rate = 0.24): number {
  const net = lines.reduce((sum, line) => sum + lineTotal(line.price, line.quantity), 0); // before VAT
  if (net > 1_000 && /bulk|trade/i.test(lines[0]?.note ?? "")) {
    console.log(\`batch $i: \${net.toFixed(2)} (bulk)\`);
  }
  return Math.round(net * (1 + rate) * 100) / 100;
}

EOF
  done
} > src/big.ts
# Over a megabyte: coloured off the main thread, shown plain first if the colours take longer than a moment.
for i in {1..9}; do cat src/big.ts; done > src/huge.ts
cat > src/CartView.swift <<'EOF'
import SwiftUI

/// The basket, one row per item. Prices come from "http://localhost:8000/prices" // not a comment
@MainActor
struct CartView: View {
    @State private var items: [Item] = []
    let currency = "EUR"

    var body: some View {
        List(items) { item in
            Text("\(item.name): \(item.price, format: .currency(code: currency))")
        }
        .task { items = await Item.load() } // refresh on appear
    }
}
EOF
cat > scripts/deploy.sh <<'EOF'
#!/bin/sh
# Deploy the shop to one region.
set -eu
REGION=${1:-eu}
export PORT=8000
echo "Deploying to $REGION on http://localhost:$PORT" # progress
for f in src/*.ts; do
  npx tsc --noEmit "$f" || exit 1
done
EOF
chmod +x scripts/deploy.sh
mkdir -p plc
cat > plc/FB_Conveyor.TcPOU <<'EOF'
<?xml version="1.0" encoding="utf-8"?>
<TcPlcObject Version="1.1.0.1" ProductVersion="3.1.4024.12">
  <POU Name="FB_Conveyor" Id="{5d3c1a2b-0000-4000-8000-000000000001}" SpecialFunc="None">
    <Declaration><![CDATA[FUNCTION_BLOCK FB_Conveyor
VAR_INPUT
    bEnable : BOOL;                  // start the belt
    tDelay  : TIME := T#2S;          (* spin-up time *)
END_VAR
VAR
    fbTimer : TON;
    eState  : E_ConveyorState := E_ConveyorState.Idle;
    sName   : STRING(80) := 'Belt $'A$'';
END_VAR
]]></Declaration>
    <Implementation>
      <ST><![CDATA[fbTimer(IN := bEnable, PT := tDelay);
IF fbTimer.Q AND eState = E_ConveyorState.Idle THEN
    eState := E_ConveyorState.Running;
END_IF]]></ST>
    </Implementation>
  </POU>
</TcPlcObject>
EOF
# A runnable script with a long name, for the tree's middle truncation and its row actions.
print '"""Check the release before tagging."""\nimport argparse\n\nparser = argparse.ArgumentParser()\nparser.add_argument("--tag", help="the release tag")\nprint(parser.parse_args())' > scripts/check_release_before_tagging_the_billing_service.py
git add -A; as Tess commit -q -m "Add a guide, the instruction file and sample orders"

# The merge variant: the basket's totals, then Aiko's branch and the current one change them in different ways, so
# merging fix/cart-tax stops with three conflicts in src/cart.ts and four changes git merges on its own.
if [ "$variant" = merge ]; then
  cat > src/cart.ts <<'EOF'
export type Line = { price: number; quantity: number };

const VAT_RATE = 0.24;

/** One line's total, rounded to cents. */
export function lineTotal(price: number, quantity: number): number {
  return Math.round(price * quantity * 100) / 100;
}

/** The basket's total before tax. */
export function subtotal(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + lineTotal(line.price, line.quantity), 0);
}

/** The basket's total with VAT. */
export function total(lines: Line[]): number {
  return subtotal(lines) * (1 + VAT_RATE);
}

export function describe(lines: Line[]): string {
  return `${lines.length} items`;
}

export const FREE_SHIPPING_FROM = 50;
EOF
  as Tess commit -q -am "Add the basket's totals"
  git switch -q -c fix/cart-tax
  cat > src/cart.ts <<'EOF'
export type Line = { price: number; quantity: number };

const VAT_RATES: Record<string, number> = { eu: 0.24, uk: 0.2 };

/** One line's total, rounded to cents. */
export function lineTotal(price: number, quantity: number): number {
  return Number((price * quantity).toFixed(2));
}

/** The basket's total before tax, in euros. */
export function subtotal(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + lineTotal(line.price, line.quantity), 0);
}

export function isEmpty(lines: Line[]): boolean {
  return lines.length === 0;
}

/** The basket's total with VAT. */
export function total(lines: Line[], region = "eu"): number {
  return subtotal(lines) * (1 + VAT_RATES[region]);
}

export function describe(lines: Line[]): string {
  return `${lines.length} items`;
}

export const FREE_SHIPPING_FROM = 40;
EOF
  as Aiko commit -q -am "Take the VAT rate per region"
  git switch -q feat/readme-steps
  cat > src/cart.ts <<'EOF'
export type Line = { price: number; quantity: number };

const VAT_RATE = 0.24;

/** One line's total, rounded to cents. */
export function lineTotal(price: number, quantity: number): number {
  return Math.round((price * quantity + Number.EPSILON) * 100) / 100;
}

/** The basket's total before tax. */
export function subtotal(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + lineTotal(line.price, line.quantity), 0);
}

/** The basket's total with VAT. */
export function total(lines: Line[]): number {
  return Math.round(subtotal(lines) * (1 + VAT_RATE) * 100) / 100;
}

export function describe(lines: Line[]): string {
  return lines.length === 1 ? "1 item" : `${lines.length} items`;
}

export const FREE_SHIPPING_FROM = 60;
EOF
  as Tess commit -q -am "Round half-cents up and raise the free shipping line"
fi

# Uncommitted work: one edit to prose, one to code, one new file.
[ "$variant" = merge ] || print "export const VAT = 0.24;" >> src/cart.ts
print "\nSee docs/architecture.md for the request path." >> README.md
print '"""Re-send invoices that failed."""\nimport argparse\n\nparser = argparse.ArgumentParser()\nparser.add_argument("--since", help="ISO date")\nprint(parser.parse_args())' > scripts/backfill.py

# For the Branches tool window: a second remote (your own fork, with a spike of yours, so the branch menu never asks
# for a summary of it), and a worktree no session uses on a branch of its own. The worktree sits in a hidden folder
# at the workspace's top, so the repo scan never lists it as a repo; none of this changes the demo repo's status.
git init -q --bare -b main "$ws/demo-fork.git"; git remote add fork "$ws/demo-fork.git"
git worktree add -q -b spike/tax-rules "$ws/.worktrees/demo-spike" main
print 'export const TAX_RULES = { eu: 0.24 };' > "$ws/.worktrees/demo-spike/src/tax.ts"
git -C "$ws/.worktrees/demo-spike" add -A; as Tess -C "$ws/.worktrees/demo-spike" commit -q -m "Try tax rules per region"
print 'export const TAX_RULES = { eu: 0.24, jp: 0.1 };' > "$ws/.worktrees/demo-spike/src/tax.ts"
as Tess -C "$ws/.worktrees/demo-spike" commit -q -am "Add the yen rule"
print '// tax is rounded per line, like the totals' >> "$ws/.worktrees/demo-spike/src/cart.ts"
as Tess -C "$ws/.worktrees/demo-spike" commit -q -am "Round tax per line"
git push -q fork spike/tax-rules; git fetch -q fork
git worktree add -q -b hotfix/timeout "$ws/.worktrees/demo-hotfix" main
print 'timeout: 45' >> "$ws/.worktrees/demo-hotfix/config/settings.yml"
git -C "$ws/.worktrees/demo-hotfix" add -A; as Jonas -C "$ws/.worktrees/demo-hotfix" commit -q -m "Raise the request timeout"
git worktree remove "$ws/.worktrees/demo-spike"; git branch -q -D spike/tax-rules # on the fork only

# --- plc-line (repo checks) -----------------------------------------------------------------------------
# A TwinCAT-style project with things the Problems checks find: a key-shaped string (the sidebar's secret mark), a
# CLAUDE.md that doesn't import AGENTS.md, a dead `make test`, CRLF files with no .gitattributes, an unignored .env
# and settings.local.json, and a Safety folder (named as safety code with  -plcSafetyFolders Safety).
mkdir -p "$ws/plc-line"/{PLC/POUs,Safety,tools,docs,.claude}; cd "$ws/plc-line"
git init -q -b main; git config user.name Tess; git config user.email tess@example.com
print '<?xml version="1.0"?>\n<TcSmProject Version="3.1"/>' > Line.tsproj
print '<?xml version="1.0"?>\n<Project/>' > PLC/PLC.plcproj
printf 'PROGRAM MAIN\r\nVAR\r\n  bStart : BOOL;\r\nEND_VAR\r\nEND_PROGRAM\r\n' > PLC/POUs/MAIN.TcPOU
printf 'FUNCTION_BLOCK FB_EStop\r\nEND_FUNCTION_BLOCK\r\n' > Safety/FB_EStop.TcPOU
print "# Safety project\n\nChanged only after a safety review." > Safety/README.md
print "# plc-line\n\nPackaging line PLC (TwinCAT 3).\n\n- Build: open \`Line.tsproj\` and build \`PLC/PLC.plcproj\`.\n- Test: \`make test\`\n- Never change \`Safety/\` without a safety review." > AGENTS.md
print "# plc-line\n\n- British spelling in comments.\n- Ask before touching the safety project." > CLAUDE.md
# Not a real key: an obviously fake AWS-style id, put together here so this script itself never contains one.
fake="TESTONLY00000000"
print "\"\"\"Upload recipes to the line PC.\"\"\"\n# Not a real key: scripts/fixture.sh writes it to show the secret warning.\nACCESS_KEY_ID = \"AKIA${fake}\"" > tools/upload.py
print "# Uploading\n\nAWS's documentation uses AKIAIOSFODNN7EXAMPLE as its sample key; the health check skips it." > docs/upload.md
git add -A; as Tess commit -q -m "Start the line PLC project"
print "ADS_NET_ID=5.1.204.160.1.1" > .env
print '{ "permissions": { "allow": ["Bash(make:*)"] } }' > .claude/settings.local.json
echo "$ws"
