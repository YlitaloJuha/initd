import type { ReactNode } from 'react'
import { ArrowUp, ChevronDown, ChevronRight, FileText, Folder, Globe, Image, Pin, Quote } from 'lucide-react'
import { SideHead } from '../round3/ide'

/** Inline code chip, as in a rendered markdown preview. */
export function C({ children }: { children: ReactNode }) {
  return <span className="rounded bg-(--sel) px-1 py-px font-mono text-[0.88em] text-(--ink)">{children}</span>
}

type Row = [depth: number, kind: 'dir' | 'open' | 'file', name: string, note?: string]

const home: Row[] = [
  [0, 'open', 'skills'],
  [1, 'file', 'release-notes.md'],
  [1, 'file', 'review-pr.md'],
  [0, 'open', 'wiki'],
  [1, 'file', 'coding-standards.md'],
  [1, 'file', 'decisions.md'],
  [1, 'file', 'glossary.md'],
  [1, 'file', 'learned.md', '3 to review'],
  [1, 'file', 'preferences.md'],
  [0, 'open', 'projects'],
  [1, 'file', 'api-gateway.md'],
  [1, 'file', 'billing-core.md'],
  [1, 'file', 'web-app.md'],
  [0, 'file', 'house-rules.md'],
  [0, 'file', 'repos.yaml'],
]

const repos: [area: string, rows: [name: string, note?: string][]][] = [
  ['Platform', [['api-gateway', 'needs you'], ['billing-core', '●'], ['infra']]],
  ['Product', [['web-app', '●'], ['mobile'], ['design-system', '●']]],
]

/** Explorer: the home repo as real files, then every other repo, grouped by area. */
export function FileTree({ active }: { active?: string }) {
  return (
    <div className="min-h-0 flex-1 overflow-hidden">
      <SideHead>Explorer</SideHead>
      <div className="flex items-center gap-1 px-3 py-1 text-[11px] font-bold uppercase tracking-wide">
        <ChevronDown size={13} /> home
      </div>
      {home.map(([depth, kind, name, note]) => (
        <div
          key={name}
          className={`flex items-center gap-1.5 py-[3px] pr-3 ${name === active ? 'bg-(--sel) text-(--ink)' : 'text-(--mute)'}`}
          style={{ paddingLeft: 26 + depth * 14 }}
        >
          {kind === 'file' ? <FileText size={13} className="shrink-0 text-(--faint)" /> : <Folder size={13} className="shrink-0 text-(--faint)" />}
          <span className="truncate">{name}</span>
          {note && <span className="ml-auto shrink-0 text-[10.5px] text-(--accent)">{note}</span>}
        </div>
      ))}
      {repos.map(([area, rows]) => (
        <div key={area} className="mt-3">
          <div className="px-4 pb-0.5 text-[10px] font-medium uppercase tracking-[0.1em] text-(--faint)">{area}</div>
          {rows.map(([name, note]) => (
            <div key={name} className="flex items-center gap-1 px-3 py-[3px] text-[11px] font-bold uppercase tracking-wide">
              <ChevronRight size={13} className="text-(--mute)" /> {name}
              {note && <span className="ml-auto text-[10.5px] font-normal normal-case tracking-normal text-(--accent)">{note}</span>}
            </div>
          ))}
        </div>
      ))}
    </div>
  )
}

function Folded({ children }: { children: ReactNode }) {
  return (
    <div className="mt-2 flex items-center gap-1.5 rounded border border-(--border) px-2.5 py-1.5 text-[12px] text-(--mute)">
      <ChevronRight size={12} className="text-(--faint)" /> {children}
      <span className="ml-auto font-mono text-[10.5px] text-(--faint)">folded</span>
    </div>
  )
}

function You({ time, children }: { time: string; children: ReactNode }) {
  return (
    <div className="mt-7 first:mt-0">
      <div className="flex items-baseline gap-2 border-b border-(--border) pb-1.5">
        <span className="text-(--faint)">#</span>
        <span className="text-[15px] font-semibold text-(--ink)">{children}</span>
        <span className="ml-auto shrink-0 font-mono text-[10.5px] text-(--faint)">you · {time}</span>
      </div>
    </div>
  )
}

/** A session rendered like a markdown document: your prompts are headings, Claude's work folds away. */
export function SessionDoc({ size = 13.5 }: { size?: number }) {
  return (
    <div className="leading-[1.65] text-(--ink)" style={{ fontSize: size }}>
      <You time="17:40">The auth test fails randomly in CI. Find out why and fix it.</You>
      <p className="mt-3">
        It fails about one run in thirty. <C>TestSessionExpiry</C> sleeps 40 ms and then compares token expiry against the real
        clock, so a slow CI runner tips it over.
      </p>
      <Folded>14 steps · reproduced in 31 runs, read 6 files in auth/</Folded>

      <You time="18:05">Don't touch the middleware.</You>
      <p className="mt-3">
        Understood. Both fixes stay inside <C>auth/session.go</C> and its test. Nothing is committed.
      </p>
      <Folded>5 steps · drafted two fixes, 2 files changed</Folded>

      <div className="mt-7 rounded border border-(--border) bg-(--side) p-4">
        <div className="flex items-center gap-2 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--accent)">
          <span className="size-1.5 rounded-full bg-(--accent)" /> Waiting for you · 02:13
        </div>
        <p className="mt-2">
          Should I mock the clock, or keep the real clock and retry? <C>house-rules.md</C> prefers deterministic tests, so I
          lean towards mocking.
        </p>
        <div className="mt-3 flex flex-wrap gap-2 whitespace-nowrap text-[12px]">
          <button className="rounded bg-(--accent) px-3 py-1.5 font-medium text-(--bar)">Mock the clock</button>
          <button className="rounded border border-(--border) px-3 py-1.5">Retry instead</button>
          <button className="px-2 py-1.5 text-(--mute)">Show both diffs</button>
        </div>
      </div>
    </div>
  )
}

export function Composer() {
  return (
    <div className="flex items-center rounded-md border border-(--border) bg-(--side) px-3.5 py-2.5 text-(--faint)">
      Reply…
      <span className="ml-auto flex size-5 items-center justify-center rounded bg-(--sel) text-(--mute)">
        <ArrowUp size={12} />
      </span>
    </div>
  )
}

/** Scroll rail: one tick per turn, so a long session is never a wall to scroll through. */
export function TurnRail() {
  return (
    <div className="flex w-5 shrink-0 flex-col items-center gap-[46px] border-l border-(--border) pt-10">
      {[0, 1, 2].map((i) => (
        <span key={i} className={`h-[3px] w-2.5 rounded-full ${i === 2 ? 'bg-(--accent)' : 'bg-(--faint)'}`} />
      ))}
    </div>
  )
}

export function PinnedColumn() {
  return (
    <aside className="w-[280px] shrink-0 border-l border-(--border) bg-(--side)">
      <div className="flex h-9 items-center gap-1.5 border-b border-(--border) px-4 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--mute)">
        <Pin size={11} /> Pinned
      </div>
      <div className="border-b border-(--border) p-4">
        <div className="flex items-center gap-1.5 text-[11px] text-(--mute)">
          <Quote size={11} /> house-rules.md
        </div>
        <p className="mt-2 border-l-2 border-(--faint) pl-3 text-[13px] leading-snug">Tests never sleep and never read the wall clock.</p>
      </div>
      <div className="border-b border-(--border) p-4">
        <div className="flex items-center gap-1.5 text-[11px] text-(--mute)">
          <Globe size={11} /> ci.internal/runs/88213
        </div>
        <div className="mt-2 space-y-0.5 font-mono text-[11px] leading-relaxed text-(--mute)">
          <div>ok &nbsp; auth/token &nbsp; 0.41s</div>
          <div className="text-(--del)">FAIL auth/session &nbsp; 1.92s</div>
          <div className="text-(--faint)">expected expired=false, got true</div>
        </div>
      </div>
      <div className="p-4">
        <div className="flex items-center gap-1.5 text-[11px] text-(--mute)">
          <Image size={11} /> flake-rate.png
        </div>
        <div className="mt-3 flex h-[96px] items-end gap-1.5 border-b border-(--faint)">
          {[18, 22, 15, 30, 26, 44, 38, 61, 52, 70, 64, 82].map((h, i) => (
            <span key={i} className={`flex-1 ${i > 8 ? 'bg-(--accent)' : 'bg-(--faint)'}`} style={{ height: `${h}%` }} />
          ))}
        </div>
      </div>
    </aside>
  )
}
