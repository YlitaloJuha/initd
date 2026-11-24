import type { ReactNode } from 'react'
import { ArrowUp, Check, ChevronDown, GitBranch, GitPullRequest, Globe, House, Lock, PanelRight, Plus, RotateCw, Search, Square } from 'lucide-react'
import { Lights } from '../Frame'
import { codium, vars } from '../round3/ide'

/* ───────────── frame ───────────── */

export function App5({
  sidebar, bar, children, right, status,
}: {
  sidebar: ReactNode
  bar: ReactNode
  children: ReactNode
  right?: ReactNode
  status: [string, string]
}) {
  return (
    <div className="flex h-full w-full flex-col bg-(--bg) font-sans text-[12.5px] text-(--ink)" style={vars(codium)}>
      <div className="flex h-9 shrink-0 items-center border-b border-(--border) bg-(--bar) px-3.5">
        <Lights muted />
        <span className="mx-auto text-[11.5px] text-(--faint)">initd</span>
        <PanelRight size={15} className={right ? 'text-(--ink)' : 'text-(--faint)'} />
      </div>
      <div className="flex min-h-0 flex-1">
        <aside className="flex w-[216px] shrink-0 flex-col border-r border-(--border) bg-(--side)">{sidebar}</aside>
        <div className="relative flex min-w-0 flex-1 flex-col">
          <div className="flex h-10 shrink-0 items-center gap-2 border-b border-(--border) px-4">{bar}</div>
          <div className="flex min-h-0 flex-1 flex-col">{children}</div>
        </div>
        {right}
      </div>
      <div className="flex h-6 shrink-0 items-center border-t border-(--border) bg-(--bar) px-3 font-mono text-[10.5px] text-(--mute)">
        {status[0]}
        <span className="ml-auto">{status[1]}</span>
      </div>
    </div>
  )
}

/* ───────────── all repos ───────────── */

type Repo = [name: string, state?: 'live' | 'you' | 'remote', prs?: number]
const groups: [string, Repo[]][] = [
  ['Platform', [['api-gateway', 'you', 2], ['auth-service'], ['billing-core', 'live', 1], ['infra']]],
  ['Product', [['web-app', 'live', 1], ['mobile'], ['design-system', 'live', 1]]],
  ['Not cloned', [['data-pipelines', 'remote'], ['docs-site', 'remote'], ['legacy-admin', 'remote']]],
]

export function RepoList({ active }: { active: string }) {
  const row = (on: boolean) => `mx-2 flex items-center gap-2 rounded px-2 py-[5px] ${on ? 'bg-(--sel) text-(--ink)' : ''}`
  return (
    <>
      <div className="h-2.5" />
      <div className={row(active === 'all')}>
        <GitPullRequest size={13} className="text-(--mute)" /> All pull requests
        <span className="ml-auto font-mono text-[10.5px] text-(--mute)">5</span>
      </div>
      <div className={row(active === 'home')}>
        <House size={13} className="text-(--mute)" /> home
      </div>
      {groups.map(([name, repos]) => (
        <div key={name} className="mt-3">
          <div className="px-4 pb-1 text-[10px] font-medium uppercase tracking-[0.1em] text-(--faint)">{name}</div>
          {repos.map(([repo, state, prs]) => (
            <div key={repo} className={`${row(active === repo)} ${state === 'remote' ? 'text-(--faint)' : active === repo ? '' : 'text-(--mute)'}`}>
              <span className="flex w-[13px] justify-center">
                {state === 'live' && <span className="size-1.5 animate-pulse rounded-full bg-(--accent)" />}
                {state === 'you' && <span className="size-1.5 rounded-full ring-2 ring-(--accent)" />}
              </span>
              {repo}
              {prs && <span className="ml-auto font-mono text-[10.5px] text-(--faint)">{prs}</span>}
            </div>
          ))}
        </div>
      ))}
      <div className="mt-auto border-t border-(--border) px-4 py-2.5 text-[11px] text-(--faint)">11 repos · 3 agents working
        <span className="float-right font-mono text-[10.5px]">⌘K</span>
      </div>
    </>
  )
}

/* ───────────── branch picker ───────────── */

export function BranchButton({ repo, branch, open, readOnly, note }: { repo: string; branch: string; open?: boolean; readOnly?: boolean; note?: string }) {
  return (
    <>
      <span className="font-medium">{repo}</span>
      <span className="text-(--faint)">/</span>
      <span className={`flex items-center gap-1.5 rounded border px-2 py-1 font-mono text-[11.5px] ${open ? 'border-(--mute) bg-(--sel)' : 'border-(--border)'}`}>
        {readOnly ? <Lock size={11} className="text-(--mute)" /> : <GitBranch size={11} className="text-(--mute)" />}
        {branch}
        <ChevronDown size={12} className="text-(--mute)" />
      </span>
      {readOnly && <span className="rounded bg-(--sel) px-1.5 py-0.5 text-[10.5px] text-(--mute)">read-only</span>}
      {note && <span className="text-[11.5px] text-(--mute)">{note}</span>}
    </>
  )
}

const mine: [string, string, ('current' | 'live' | 'warn')?][] = [
  ['feat/checkout-redesign', '6 behind main · PR #487', 'current'],
  ['chore/react-19', 'Claude is working · 40%', 'live'],
  ['main', 'up to date'],
]
const theirs: [string, string, string, string][] = [
  ['Aiko', 'fix/cart-rounding', 'Rounds line totals per item instead of per order.', '2h'],
  ['Jonas', 'feat/dark-tokens', 'Renames colour tokens. Overlaps with your checkout styles.', '5h'],
  ['Mira', 'spike/server-cart', 'Moves cart state to the server. Early; 3 commits.', '2d'],
]

export function BranchMenu() {
  return (
    <div className="absolute left-[92px] top-[38px] z-10 w-[430px] overflow-hidden rounded-lg border border-(--border) bg-(--side) shadow-[0_18px_50px_rgba(0,0,0,0.55)]">
      <div className="px-3 pb-1 pt-2.5 text-[10px] font-medium uppercase tracking-[0.1em] text-(--faint)">Yours</div>
      {mine.map(([name, note, state]) => (
        <div key={name} className={`flex items-center gap-2 px-3 py-1.5 ${state === 'current' ? 'bg-(--sel)' : ''}`}>
          <span className="flex w-3.5 justify-center">
            {state === 'current' && <Check size={12} />}
            {state === 'live' && <span className="size-1.5 animate-pulse rounded-full bg-(--accent)" />}
          </span>
          <span className="font-mono text-[11.5px]">{name}</span>
          <span className={`ml-auto text-[11px] ${state === 'live' ? 'text-(--accent)' : 'text-(--mute)'}`}>{note}</span>
        </div>
      ))}
      <div className="mt-1.5 flex items-center gap-1.5 border-t border-(--border) px-3 pb-1 pt-2.5 text-[10px] font-medium uppercase tracking-[0.1em] text-(--faint)">
        <Lock size={10} /> Colleagues · read-only
      </div>
      {theirs.map(([who, name, line, age], i) => (
        <div key={name} className={`flex gap-2 px-3 py-1.5 ${i === 1 ? 'bg-(--sel)/50' : ''}`}>
          <span className="mt-0.5 flex size-3.5 shrink-0 items-center justify-center rounded-full bg-(--sel) text-[8.5px] font-semibold text-(--mute)">
            {who[0]}
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex items-baseline gap-2">
              <span className="font-mono text-[11.5px]">{name}</span>
              <span className="text-[11px] text-(--faint)">{who}</span>
              <span className="ml-auto font-mono text-[10.5px] text-(--faint)">{age}</span>
            </div>
            <div className="truncate text-[11.5px] text-(--mute)">{line}</div>
          </div>
        </div>
      ))}
      <div className="mt-1.5 flex items-center gap-2 border-t border-(--border) px-3 py-2 text-(--mute)">
        <Plus size={12} /> New branch from main
      </div>
    </div>
  )
}

/* ───────────── chat ───────────── */

export function Me({ children }: { children: ReactNode }) {
  return (
    <div className="flex justify-end">
      <div className="max-w-[80%] rounded-2xl rounded-br-md bg-(--sel) px-3.5 py-2 text-[13px] leading-relaxed">{children}</div>
    </div>
  )
}

export function Claude({ children }: { children: ReactNode }) {
  return <div className="text-[13px] leading-[1.65]">{children}</div>
}

export function Step({ children, live, time }: { children: ReactNode; live?: boolean; time?: string }) {
  return (
    <div className={`flex items-center gap-2 py-[3px] text-[12px] ${live ? 'text-(--ink)' : 'text-(--mute)'}`}>
      <span className="flex w-3 justify-center">
        {live ? (
          <span className="relative flex size-1.5">
            <span className="absolute inline-flex size-full animate-ping rounded-full bg-(--accent)" />
            <span className="relative inline-flex size-1.5 rounded-full bg-(--accent)" />
          </span>
        ) : (
          <Check size={11} className="text-(--faint)" />
        )}
      </span>
      {children}
      {time && <span className="ml-auto font-mono text-[10.5px] text-(--faint)">{time}</span>}
    </div>
  )
}

export function Caret() {
  return <span className="ml-0.5 inline-block h-[14px] w-[6px] translate-y-[2px] animate-pulse bg-(--accent)" />
}

export function Composer({ placeholder = 'Message Claude…', live }: { placeholder?: string; live?: boolean }) {
  return (
    <div className="flex items-center rounded-xl border border-(--border) bg-(--side) px-3.5 py-2.5 text-(--faint)">
      {placeholder}
      <span className={`ml-auto flex size-6 items-center justify-center rounded-lg ${live ? 'bg-(--accent) text-(--bar)' : 'bg-(--sel) text-(--mute)'}`}>
        {live ? <Square size={10} fill="currentColor" /> : <ArrowUp size={13} />}
      </span>
    </div>
  )
}

/* ───────────── side browser ───────────── */

export function BrowserPane({ fresh }: { fresh?: boolean }) {
  return (
    <aside className="flex w-[430px] shrink-0 flex-col border-l border-(--border) bg-(--side)">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-(--border) px-3">
        <RotateCw size={12} className={`text-(--mute) ${fresh ? 'animate-spin' : ''}`} />
        <div className="flex min-w-0 flex-1 items-center gap-2 rounded border border-(--border) bg-(--bg) px-2 py-1 font-mono text-[11px]">
          <Globe size={11} className="shrink-0 text-(--mute)" />
          localhost:5173<span className="text-(--mute)">/checkout</span>
        </div>
        <span className="rounded bg-(--sel) px-1.5 py-0.5 font-mono text-[10.5px] text-(--mute)">:5173</span>
        <span className="font-mono text-[10.5px] text-(--faint)">:6006</span>
      </div>

      {/* The page Claude is serving: light, because it is the real site, not the app. */}
      <div className="min-h-0 flex-1 bg-[#f4f4f1] p-6 text-[#1c1c1a]">
        <div className="text-[18px] font-semibold">Checkout</div>
        <div className="mt-4 rounded-xl bg-white p-5 shadow-sm">
          <div className="text-[11px] font-medium uppercase tracking-wider text-[#8b8b85]">Order summary</div>
          {[
            ['Linen shirt × 2', '€118.00'],
            ['Canvas tote', '€34.00'],
          ].map(([a, b]) => (
            <div key={a} className="flex justify-between border-b border-[#eeeeea] py-2.5 text-[13px]">
              {a} <span>{b}</span>
            </div>
          ))}
          <div className={`-mx-2 mt-2 rounded-lg px-2 ${fresh ? 'ring-2 ring-[#d97757]' : ''}`}>
            {[
              ['Subtotal', '€152.00'],
              ['Tax', '€36.48'],
            ].map(([a, b]) => (
              <div key={a} className="flex justify-between py-1.5 text-[12.5px] text-[#6b6b66]">
                {a} <span>{b}</span>
              </div>
            ))}
            <div className="flex justify-between py-1.5 text-[14px] font-semibold">
              Total <span>€188.48</span>
            </div>
          </div>
          <div className="mt-4 rounded-lg bg-[#1c1c1a] py-2.5 text-center text-[13px] font-medium text-white">Pay €188.48</div>
        </div>
        {fresh && <div className="mt-3 text-center text-[11px] text-[#d97757]">Changed just now · totals rows</div>}
      </div>

      <div className="flex h-7 shrink-0 items-center gap-2 border-t border-(--border) px-3 font-mono text-[10.5px] text-(--mute)">
        <span className="size-1.5 rounded-full bg-(--add)" />
        npm run dev · started by Claude
        <span className="ml-auto text-(--faint)">{fresh ? 'reloaded 1s ago' : 'no errors'}</span>
      </div>
    </aside>
  )
}

/* ───────────── ⌘K ───────────── */

const hits: [kind: string, text: string, hint: string][] = [
  ['branch', 'feat/checkout-redesign', 'web-app · yours'],
  ['branch', 'fix/cart-rounding', 'web-app · Aiko · read-only'],
  ['pr', '#487 Checkout redesign', 'web-app · conflict with main'],
  ['repo', 'checkout-service', 'not cloned · clone and open'],
  ['chat', 'Ask Claude: “check…”', 'in web-app'],
]

/** The only search in the app: no bars anywhere, one palette for repos, branches, PRs and chat. */
export function Palette() {
  return (
    <div className="absolute inset-0 z-20 bg-black/45">
      <div className="mx-auto mt-[110px] w-[520px] overflow-hidden rounded-xl border border-(--border) bg-(--side) shadow-[0_24px_70px_rgba(0,0,0,0.6)]">
        <div className="flex items-center gap-2.5 border-b border-(--border) px-4 py-3 text-[14px]">
          <Search size={14} className="text-(--mute)" />
          check
          <span className="-ml-2 inline-block h-4 w-px animate-pulse bg-(--ink)" />
          <span className="ml-auto font-mono text-[10.5px] text-(--faint)">esc</span>
        </div>
        {hits.map(([kind, text, hint], i) => (
          <div key={text} className={`flex items-center gap-3 px-4 py-2 ${i === 0 ? 'bg-(--sel)' : ''}`}>
            <span className="w-11 font-mono text-[10.5px] text-(--faint)">{kind}</span>
            <span className={kind === 'branch' ? 'font-mono text-[12px]' : ''}>{text}</span>
            <span className="ml-auto text-[11.5px] text-(--mute)">{hint}</span>
          </div>
        ))}
        <div className="border-t border-(--border) px-4 py-2 font-mono text-[10.5px] text-(--faint)">↑↓ move · ⏎ open · ⌘⏎ open beside</div>
      </div>
    </div>
  )
}
