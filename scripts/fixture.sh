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
EOF
print "# demo\n\nA small shop back end.\n\n- Test: \`make test\`\n- Run: \`make dev\`\n- Totals are rounded per line, never per order." > CLAUDE.md
print -n "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" | base64 -d > docs/diagram.png
mkdir -p data; print "order,customer,region,total" > data/orders.csv
for i in {1..4000}; do print "$i,acme-$((i % 37)),eu,$((i * 7 % 500)).00"; done >> data/orders.csv
git add -A; as Tess commit -q -m "Add a guide, the instruction file and sample orders"

# Uncommitted work: one edit to prose, one to code, one new file.
print "export const VAT = 0.24;" >> src/cart.ts
print "\nSee docs/architecture.md for the request path." >> README.md
print '"""Re-send invoices that failed."""\nimport argparse\n\nparser = argparse.ArgumentParser()\nparser.add_argument("--since", help="ISO date")\nprint(parser.parse_args())' > scripts/backfill.py
echo "$ws"
