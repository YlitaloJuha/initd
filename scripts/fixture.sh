#!/bin/zsh
# Creates a small, repeatable workspace for trying the app without touching real repos:
#   <dir>/home   the shared home repo (house rules, skills, wiki, project notes)
#   <dir>/demo   a project on a feature branch, behind main, with uncommitted changes and a local "remote"
#                that also holds two colleagues' branches
#   scripts/fixture.sh <dir>     (the folder is replaced if it exists)
set -e
[ -n "$1" ] || { echo "usage: scripts/fixture.sh <dir>"; exit 2; }
ws=$1
case "$ws" in /|"$HOME"|"$HOME/") echo "refusing to use $ws"; exit 2 ;; esac
rm -rf "$ws"; mkdir -p "$ws"; ws=$(cd "$ws" && pwd)

as() { # as <name> <git arguments…>: commit as that person, at a fixed moment so runs are identical
  local who=$1; shift
  GIT_AUTHOR_NAME=$who GIT_AUTHOR_EMAIL="${who:l}@example.com" GIT_COMMITTER_NAME=$who GIT_COMMITTER_EMAIL="${who:l}@example.com" \
  GIT_AUTHOR_DATE="2026-11-20T09:00:00" GIT_COMMITTER_DATE="2026-11-20T09:00:00" git "$@"
}

# --- home -----------------------------------------------------------------------------------------------
mkdir -p "$ws/home"/{skills/review-pr,wiki,projects}; cd "$ws/home"
git init -q -b main; git config user.name Tess; git config user.email tess@example.com
print "# House rules\n\n- Tests never sleep.\n- British spelling in prose.\n- Prefer the standard library." > house-rules.md
print -- "---\nname: review-pr\ndescription: Review a pull request against the house rules.\n---\n\nRead the diff, then list risks first." > skills/review-pr/SKILL.md
print "# Release notes\n\nGroup changes as Added, Changed, Fixed." > skills/release-notes.md
print "# Coding standards\n\n- Conventional Commits.\n- One reason to change per pull request." > wiki/coding-standards.md
print "# Glossary\n\n- **Station**: one test bench on the line." > wiki/glossary.md
print "# Decisions\n\n- 2026-11-02 Keep the seed script idempotent." > wiki/decisions.md
print "# Learned\n\n## To review\n\n- 2026-11-24 Wants a flat black editor look.\n\n## Accepted\n\n- 2026-11-20 Uses British spelling." > wiki/learned.md
print "# demo\n\n- Uses port 8000.\n- The seed script must stay idempotent." > projects/demo.md
git add -A; as Tess commit -q -m "Start the home repo"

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
print '#!/bin/sh\n# Start the local server.\necho "Serving on http://localhost:8000"' > scripts/serve.sh; chmod +x scripts/serve.sh
print 'export function lineTotal(price: number, quantity: number): number {\n  return Math.round(price * quantity * 100) / 100;\n}' > src/cart.ts
print 'import { lineTotal } from "../cart";\n\nexport function Cart({ items }: { items: { price: number; quantity: number }[] }) {\n  const total = items.reduce((sum, item) => sum + lineTotal(item.price, item.quantity), 0);\n  return <output>{total}</output>;\n}' > src/components/Cart.tsx
print ':root {\n  --ink: #1f1f1f;\n  --paper: #ffffff;\n  --accent: #d97757;\n}' > src/styles/tokens.css
print '{\n  "name": "demo",\n  "private": true,\n  "scripts": { "dev": "sh scripts/serve.sh", "test": "node --test" }\n}' > package.json
print 'dev:\n\tsh scripts/serve.sh\n\ntest:\n\tpython -m pytest -q' > Makefile
print 'port: 8000\nregion: eu\nfeatures:\n  rounding: per-item' > config/settings.yml
print "# Architecture\n\nRequests enter through \`src/cart.ts\`; totals are rounded per line." > docs/architecture.md
print 'from scripts import seed_db  # noqa: F401\n\n\ndef test_placeholder():\n    assert 1 + 1 == 2' > tests/test_seed.py
print "node_modules/\n__pycache__/\n.venv/" > .gitignore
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
EOF
print "# demo\n\nA small shop back end.\n\n- Test: \`make test\`\n- Run: \`make dev\`\n- Totals are rounded per line, never per order." > CLAUDE.md
print -n "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" | base64 -d > docs/diagram.png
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
git add -A; as Tess commit -q -m "Add a guide, the instruction file and sample orders"

# Uncommitted work: one edit to prose, one to code, one new file.
print "export const VAT = 0.24;" >> src/cart.ts
print "\nSee docs/architecture.md for the request path." >> README.md
print '"""Re-send invoices that failed."""\nimport argparse\n\nparser = argparse.ArgumentParser()\nparser.add_argument("--since", help="ISO date")\nprint(parser.parse_args())' > scripts/backfill.py
echo "$ws"
