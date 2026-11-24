import type { ReactNode } from 'react'
import { Check, ChevronDown, FileText, Folder, Play, SlidersHorizontal, Sparkles, Square } from 'lucide-react'
import { App5, BranchButton, Composer } from '../round5/parts'

/* ───────────── file tree with run icons ───────────── */

type Row = [depth: number, kind: 'dir' | 'file', name: string, run?: 'plain' | 'params' | 'running']
const rows: Row[] = [
  [0, 'dir', 'scripts'],
  [1, 'file', 'backfill_invoices.py', 'params'],
  [1, 'file', 'export_report.py', 'params'],
  [1, 'file', 'seed_db.py', 'plain'],
  [0, 'dir', 'billing'],
  [1, 'file', 'handlers.py'],
  [1, 'file', 'models.py'],
  [1, 'file', 'webhooks.py'],
  [0, 'dir', 'tests'],
  [1, 'file', 'test_handlers.py', 'plain'],
  [1, 'file', 'test_webhooks.py', 'plain'],
  [0, 'file', 'run_server.py', 'running'],
  [0, 'file', 'Makefile', 'params'],
  [0, 'file', 'pyproject.toml'],
  [0, 'file', 'README.md'],
]

function Files({ active, open }: { active: string; open?: boolean }) {
  return (
    <>
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-(--border) px-3 text-[11.5px]">
        <span className="rounded px-2 py-1 text-(--mute)">Repos</span>
        <span className="rounded bg-(--sel) px-2 py-1">Files</span>
      </div>
      <div className="flex items-center gap-1 px-3 pb-1 pt-2.5 text-[11px] font-bold uppercase tracking-wide">
        <ChevronDown size={13} /> billing-core
      </div>
      {rows.map(([depth, kind, name, run]) => {
        const on = name === active
        return (
          <div
            key={name}
            className={`flex h-[26px] items-center gap-1.5 pr-2 ${on ? 'bg-(--sel) text-(--ink)' : 'text-(--mute)'}`}
            style={{ paddingLeft: 26 + depth * 14 }}
          >
            {kind === 'file' ? <FileText size={13} className="shrink-0 text-(--faint)" /> : <Folder size={13} className="shrink-0 text-(--faint)" />}
            <span className="truncate">{name}</span>
            <span className="ml-auto flex shrink-0 items-center gap-0.5">
              {run === 'running' && (
                <>
                  <span className="mr-1 font-mono text-[10px] text-(--add)">:8000</span>
                  <span className="flex size-5 items-center justify-center rounded text-(--accent)">
                    <Square size={9} fill="currentColor" />
                  </span>
                </>
              )}
              {(run === 'plain' || run === 'params') && (
                <span className={`flex size-5 items-center justify-center rounded ${on && !open ? 'bg-(--bg) text-(--ink)' : on ? 'text-(--ink)' : 'text-(--faint)'}`}>
                  <Play size={10} fill="currentColor" />
                </span>
              )}
              {run === 'params' && (
                <span className={`flex size-5 items-center justify-center rounded ${on && open ? 'bg-(--accent) text-(--bar)' : on ? 'text-(--ink)' : 'text-(--faint)'}`}>
                  <SlidersHorizontal size={11} />
                </span>
              )}
            </span>
          </div>
        )
      })}
      <div className="mt-auto space-y-1 border-t border-(--border) px-4 py-2.5 text-[11px] text-(--faint)">
        <div className="flex items-center gap-2">
          <Play size={9} fill="currentColor" /> run with last-used values
        </div>
        <div className="flex items-center gap-2">
          <SlidersHorizontal size={10} /> the file takes parameters
        </div>
      </div>
    </>
  )
}

/* ───────────── run output ───────────── */

function RunCard({ file, cmd, state, children }: { file: string; cmd: string; state: ReactNode; children: ReactNode }) {
  return (
    <div className="overflow-hidden rounded-lg border border-(--border)">
      <div className="flex items-center gap-2 bg-(--side) px-3 py-2">
        <Play size={10} fill="currentColor" className="text-(--mute)" />
        <span className="font-medium">{file}</span>
        <span className="truncate font-mono text-[10.5px] text-(--faint)">{cmd}</span>
        <span className="ml-auto shrink-0 text-[11px]">{state}</span>
      </div>
      <div className="px-3 py-2.5 font-mono text-[11.5px] leading-[1.7] text-(--mute)">{children}</div>
    </div>
  )
}

function Output({ dim }: { dim?: boolean }) {
  return (
    <div className={`min-h-0 flex-1 overflow-hidden px-8 pt-6 ${dim ? 'opacity-40' : ''}`}>
      <div className="mx-auto max-w-[620px] space-y-4">
        <RunCard
          file="seed_db.py"
          cmd="python scripts/seed_db.py"
          state={
            <span className="flex items-center gap-1.5 text-(--add)">
              <Check size={11} /> done · 3.2s
            </span>
          }
        >
          <div>Connecting to postgres://localhost:5432/billing_dev</div>
          <div>Created 40 customers, 212 invoices, 9 plans</div>
          <div className="text-(--faint)">exit 0</div>
        </RunCard>

        <RunCard
          file="run_server.py"
          cmd="python run_server.py"
          state={
            <span className="flex items-center gap-1.5 text-(--accent)">
              <span className="size-1.5 animate-pulse rounded-full bg-(--accent)" /> running · 4m
            </span>
          }
        >
          <div>Uvicorn running on http://localhost:8000</div>
          <div>GET /health 200 · 2 ms</div>
          <div>POST /webhooks/v2 200 · 41 ms</div>
          <div className="mt-1.5 font-sans text-[11.5px] text-(--ink)">
            <span className="rounded border border-(--border) px-2 py-0.5">Open localhost:8000 beside</span>
          </div>
        </RunCard>

        <div className="flex items-start gap-2.5 text-[12.5px] leading-relaxed">
          <Sparkles size={13} className="mt-0.5 shrink-0 text-(--accent)" />
          <span className="text-(--mute)">
            Both runs are healthy. The seed script made 212 invoices; the server has answered 14 requests with no errors.
          </span>
        </div>
      </div>
    </div>
  )
}

/** V — Run from the tree: runnable files get a play icon, and a second icon when they take parameters. */
export function RunFromTree() {
  return (
    <App5
      sidebar={<Files active="seed_db.py" />}
      bar={<BranchButton repo="billing-core" branch="feat/webhooks-v2" note="2 runs · 1 still running" />}
      status={['billing-core · feat/webhooks-v2', 'python 3.12 · .venv']}
    >
      <Output />
      <div className="px-8 pb-4 pt-2">
        <div className="mx-auto max-w-[620px]">
          <Composer placeholder="Ask about a run, or tell Claude what to run…" />
        </div>
      </div>
    </App5>
  )
}

/* ───────────── run with parameters ───────────── */

function Field({ flag, hint, children, wide }: { flag: string; hint?: string; children: ReactNode; wide?: boolean }) {
  return (
    <div className={wide ? 'col-span-2' : ''}>
      <div className="flex items-baseline gap-2 pb-1">
        <span className="font-mono text-[11px]">{flag}</span>
        {hint && <span className="truncate text-[11px] text-(--faint)">{hint}</span>}
      </div>
      {children}
    </div>
  )
}
const box = 'rounded border border-(--border) bg-(--bg) px-2.5 py-1.5 text-[12.5px]'

function Toggle({ on }: { on?: boolean }) {
  return (
    <span className={`flex h-[18px] w-8 shrink-0 items-center rounded-full px-0.5 ${on ? 'justify-end bg-(--accent)' : 'bg-(--sel)'}`}>
      <span className={`size-3.5 rounded-full ${on ? 'bg-(--bar)' : 'bg-(--mute)'}`} />
    </span>
  )
}

function ParamsForm() {
  return (
    <div className="absolute left-3 top-[52px] z-10 w-[470px] overflow-hidden rounded-lg border border-(--border) bg-(--side) shadow-[0_18px_50px_rgba(0,0,0,0.55)]">
      <div className="border-b border-(--border) px-4 py-3">
        <div className="flex items-baseline gap-2">
          <span className="text-[13.5px] font-medium">backfill_invoices.py</span>
          <span className="ml-auto text-[11px] text-(--faint)">6 options, read from argparse</span>
        </div>
        <p className="mt-0.5 text-[12px] text-(--mute)">Recreates missing invoices for one customer over a date range.</p>
        <div className="mt-2.5 flex gap-1.5 text-[11.5px]">
          <span className="rounded bg-(--sel) px-2 py-0.5">Last run</span>
          <span className="rounded border border-(--border) px-2 py-0.5 text-(--mute)">Dry run, EU</span>
          <span className="rounded border border-(--border) px-2 py-0.5 text-(--mute)">Full backfill</span>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-x-3 gap-y-3 px-4 py-3.5">
        <Field flag="customer" hint="required · Stripe customer id" wide>
          <div className={box}>cus_8841</div>
        </Field>
        <Field flag="--from" hint="date">
          <div className={box}>1 Nov 2026</div>
        </Field>
        <Field flag="--to" hint="date · default today">
          <div className={`${box} text-(--mute)`}>23 Nov 2026</div>
        </Field>
        <Field flag="--region" hint="one of">
          <div className="flex gap-1 text-[12px]">
            {['eu', 'us', 'apac'].map((r) => (
              <span key={r} className={`rounded px-2.5 py-1.5 ${r === 'eu' ? 'bg-(--ink) font-medium text-(--bar)' : 'border border-(--border) text-(--mute)'}`}>
                {r}
              </span>
            ))}
          </div>
        </Field>
        <Field flag="--batch-size" hint="number · default 500">
          <div className={`${box} text-(--mute)`}>500</div>
        </Field>
        <div className="col-span-2 space-y-2 border-t border-(--border) pt-3">
          <div className="flex items-center gap-2.5">
            <Toggle on />
            <span className="font-mono text-[11px]">--dry-run</span>
            <span className="text-[11.5px] text-(--mute)">Print what would change, write nothing</span>
          </div>
          <div className="flex items-center gap-2.5">
            <Toggle />
            <span className="font-mono text-[11px]">--verbose</span>
            <span className="text-[11.5px] text-(--mute)">Log every invoice</span>
          </div>
        </div>
      </div>

      <div className="border-t border-(--border) bg-(--bg) px-4 py-3">
        <div className="font-mono text-[11px] leading-relaxed text-(--mute)">
          python scripts/backfill_invoices.py <span className="text-(--ink)">cus_8841</span> --from{' '}
          <span className="text-(--ink)">2026-11-01</span> --region <span className="text-(--ink)">eu</span>{' '}
          <span className="text-(--ink)">--dry-run</span>
        </div>
        <div className="mt-3 flex items-center gap-2 text-[12px]">
          <button className="flex items-center gap-1.5 rounded bg-(--accent) px-3 py-1.5 font-medium text-(--bar)">
            <Play size={10} fill="currentColor" /> Run <span className="font-mono opacity-60">⏎</span>
          </button>
          <button className="rounded border border-(--border) px-3 py-1.5">Save as preset</button>
          <span className="ml-auto text-[11px] text-(--faint)">defaults are left out of the command</span>
        </div>
      </div>
    </div>
  )
}

/** W — Run with parameters: the script's own arguments as a form, with the command shown as you fill it. */
export function RunWithParams() {
  return (
    <App5
      sidebar={<Files active="backfill_invoices.py" open />}
      bar={<BranchButton repo="billing-core" branch="feat/webhooks-v2" note="2 runs · 1 still running" />}
      status={['billing-core · feat/webhooks-v2', 'python 3.12 · .venv']}
    >
      <ParamsForm />
      <Output dim />
    </App5>
  )
}
