import type { CSSProperties, ReactNode } from 'react'
import { BookOpen, ChevronDown, ChevronRight, FolderTree, GitBranch, GitPullRequest, House, MessagesSquare, Search, Settings, Users, X } from 'lucide-react'
import { Lights } from '../Frame'
import { areas, sessions, teammates } from '../data'

export type Theme = {
  bg: string // editor
  side: string // sidebar, panels
  bar: string // title, activity and status bars
  border: string
  ink: string
  mute: string
  faint: string
  sel: string
  accent: string
  add: string
  del: string
  addBg: string
  delBg: string
  dark: boolean
}

export const paper: Theme = {
  bg: '#f8f5ee', side: '#f1ede3', bar: '#ebe6da', border: '#dbd4c4', ink: '#2b2620', mute: '#857c6d', faint: '#b0a796',
  sel: '#e4ddcc', accent: '#b5562b', add: '#3f7a4d', del: '#b5442b', addBg: '#e3ecd9', delBg: '#f4dfd6', dark: false,
}
export const chalk: Theme = {
  bg: '#ffffff', side: '#f6f6f4', bar: '#efefec', border: '#e0dfda', ink: '#1a1a1a', mute: '#77756f', faint: '#adaba4',
  sel: '#e8e7e2', accent: '#d9431e', add: '#2c7a43', del: '#c2391b', addBg: '#e4f3e6', delBg: '#fbe6e0', dark: false,
}
export const graphite: Theme = {
  bg: '#1c1d20', side: '#17181a', bar: '#131416', border: '#2a2c30', ink: '#d9dbdf', mute: '#80858e', faint: '#555a62',
  sel: '#26282d', accent: '#e0a84e', add: '#7fc48e', del: '#e58a7b', addBg: '#1f2d24', delBg: '#33211f', dark: true,
}
export const ember: Theme = {
  bg: '#1a1815', side: '#151310', bar: '#110f0d', border: '#2c2822', ink: '#e9e2d3', mute: '#928a7a', faint: '#5d574c',
  sel: '#27231d', accent: '#e58a5a', add: '#9cbf86', del: '#e58a5a', addBg: '#222a1d', delBg: '#33221a', dark: true,
}

export const codium: Theme = {
  bg: '#1f1f1f', side: '#181818', bar: '#181818', border: '#2b2b2b', ink: '#cccccc', mute: '#8c8c8c', faint: '#5c5c5c',
  sel: '#2f3133', accent: '#d97757', add: '#8fc98f', del: '#f08f7a', addBg: '#1f2b21', delBg: '#33211e', dark: true,
}

export const vars = (t: Theme) =>
  ({
    '--bg': t.bg, '--side': t.side, '--bar': t.bar, '--border': t.border, '--ink': t.ink, '--mute': t.mute, '--faint': t.faint,
    '--sel': t.sel, '--accent': t.accent, '--add': t.add, '--del': t.del, '--addbg': t.addBg, '--delbg': t.delBg,
  }) as CSSProperties

const activityIcons = [House, FolderTree, GitPullRequest, MessagesSquare, Users, BookOpen]
const compactIcons = [FolderTree, MessagesSquare, GitPullRequest, House]

export function Shell({
  t, activity, sidebar, children, right, panel, status, compact = false,
}: {
  /** Files-first: no activity bar, just four small icons above the sidebar. */
  compact?: boolean
  t: Theme
  activity: number
  sidebar: ReactNode
  children: ReactNode
  right?: ReactNode
  panel?: ReactNode
  status: [string, string]
}) {
  return (
    <div className="flex h-full w-full flex-col bg-(--bg) font-sans text-[12.5px] text-(--ink)" style={vars(t)}>
      <div className="flex h-9 shrink-0 items-center border-b border-(--border) bg-(--bar) px-3.5">
        <Lights muted={t.dark} />
        <div className="mx-auto flex w-[380px] items-center gap-2 rounded-md border border-(--border) bg-(--bg) px-2.5 py-1 text-[12px] text-(--mute)">
          <Search size={12} /> Search or run anything
          <span className="ml-auto font-mono text-[10.5px] text-(--faint)">⌘K</span>
        </div>
        <span className="flex items-center gap-2 text-[11.5px] text-(--mute)">
          <span className="size-1.5 rounded-full bg-(--accent)" />3 agents working
        </span>
      </div>

      <div className="flex min-h-0 flex-1">
        <div className={`w-11 shrink-0 flex-col items-center gap-1 border-r border-(--border) bg-(--bar) py-2 ${compact ? 'hidden' : 'flex'}`}>
          {activityIcons.map((Icon, i) => (
            <span
              key={i}
              className={`relative flex size-8 items-center justify-center rounded-md ${i === activity ? 'bg-(--sel) text-(--ink)' : 'text-(--mute)'}`}
            >
              <Icon size={16} strokeWidth={1.75} />
              {(i === 2 || i === 3) && <span className="absolute right-1 top-1 size-1.5 rounded-full bg-(--accent)" />}
            </span>
          ))}
          <span className="mt-auto flex size-8 items-center justify-center text-(--mute)">
            <Settings size={16} strokeWidth={1.75} />
          </span>
        </div>

        <aside className="flex w-[244px] shrink-0 flex-col overflow-hidden border-r border-(--border) bg-(--side)">
          {compact && (
            <div className="flex h-9 shrink-0 items-center gap-1 px-3">
              {compactIcons.map((Icon, i) => (
                <span key={i} className={`relative flex size-7 items-center justify-center rounded ${i === activity ? 'text-(--ink)' : 'text-(--faint)'}`}>
                  <Icon size={15} strokeWidth={1.75} />
                  {i === 1 && <span className="absolute right-0.5 top-0.5 size-1.5 rounded-full bg-(--accent)" />}
                </span>
              ))}
            </div>
          )}
          {sidebar}
        </aside>

        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex min-h-0 flex-1">
            <main className="flex min-w-0 flex-1 flex-col">{children}</main>
            {right}
          </div>
          {panel}
        </div>
      </div>

      <div className="flex h-6 shrink-0 items-center border-t border-(--border) bg-(--bar) px-3 font-mono text-[10.5px] text-(--mute)">
        <GitBranch size={11} className="mr-1.5" />
        {status[0]}
        <span className="ml-auto">{status[1]}</span>
      </div>
    </div>
  )
}

export function SideHead({ children, extra }: { children: ReactNode; extra?: ReactNode }) {
  return (
    <div className="flex h-8 shrink-0 items-center px-4 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--mute)">
      {children}
      <span className="ml-auto font-normal normal-case tracking-normal text-(--faint)">{extra}</span>
    </div>
  )
}

const extraBranches: Record<string, { name: string; note: string }[]> = {
  'web-app': [{ name: 'feat/checkout-redesign', note: 'rebase' }],
}

/** The whole workspace: areas → repos → branches, each branch carrying its session state. */
export function WorkspaceTree({ active }: { active?: string }) {
  return (
    <>
      <SideHead extra="6 repos">Workspace</SideHead>
      <div className={`mx-2 flex items-center gap-2 rounded px-2 py-1 ${active === 'home' ? 'bg-(--sel)' : ''}`}>
        <House size={13} className="text-(--mute)" /> home
        <span className="ml-auto text-[11px] text-(--accent)">3 to review</span>
      </div>
      {areas.map((a) => (
        <div key={a.name} className="mt-2.5">
          <div className="px-4 pb-0.5 text-[10px] font-medium uppercase tracking-[0.1em] text-(--faint)">{a.name}</div>
          {a.repos.map((r) => {
            const rows = [
              ...sessions.filter((s) => s.repo === r.name).map((s) => ({ name: s.branch, note: s.status === 'waiting' ? 'needs you' : 'working' })),
              ...(extraBranches[r.name] ?? []),
            ]
            return (
              <div key={r.name}>
                <div className="mx-2 flex items-center gap-1 rounded px-2 py-1">
                  {rows.length ? <ChevronDown size={12} className="text-(--mute)" /> : <ChevronRight size={12} className="text-(--faint)" />}
                  {r.name}
                </div>
                {rows.map((b) => (
                  <div
                    key={b.name}
                    className={`mx-2 flex items-center gap-1.5 rounded py-1 pl-7 pr-2 font-mono text-[11.5px] ${
                      b.name === active ? 'bg-(--sel) text-(--ink)' : 'text-(--mute)'
                    }`}
                  >
                    <GitBranch size={11} className="shrink-0 text-(--faint)" />
                    <span className="truncate">{b.name}</span>
                    <span className="ml-auto shrink-0 pl-2">
                      {b.note === 'working' ? (
                        <span className="block size-1.5 rounded-full bg-(--accent)" />
                      ) : (
                        <span className="font-sans text-[10.5px] text-(--accent)">{b.note}</span>
                      )}
                    </span>
                  </div>
                ))}
              </div>
            )
          })}
        </div>
      ))}
      <div className="mt-auto border-t border-(--border)">
        <SideHead extra={teammates.length}>Teammates</SideHead>
        <div className="space-y-2 px-4 pb-3">
          {teammates.map((m) => (
            <div key={m.who}>
              <div className="font-mono text-[10.5px] text-(--faint)">
                {m.who.toLowerCase()} · {m.branch}
              </div>
              <div className="text-[11.5px] leading-snug text-(--mute)">{m.line}</div>
            </div>
          ))}
        </div>
      </div>
    </>
  )
}

export function Tabs({ tabs, active }: { tabs: string[]; active: number }) {
  return (
    <div className="flex h-9 shrink-0 border-b border-(--border) bg-(--side)">
      {tabs.map((name, i) => (
        <div
          key={name}
          className={`flex items-center gap-2 border-r border-(--border) px-3.5 ${
            i === active ? 'bg-(--bg) text-(--ink) shadow-[inset_0_1.5px_0_var(--accent)]' : 'text-(--mute)'
          }`}
        >
          {name}
          <X size={11} className="text-(--faint)" />
        </div>
      ))}
    </div>
  )
}

/** Bottom panel: every running session as one row. Summaries, not logs. */
export function AgentsPanel({ serif = false }: { serif?: boolean }) {
  return (
    <div className="h-[178px] shrink-0 border-t border-(--border) bg-(--side)">
      <div className="flex h-8 items-center gap-5 px-4 text-[10.5px] font-semibold uppercase tracking-[0.1em]">
        <span className="shadow-[inset_0_-1.5px_0_var(--accent)] py-2">Agents · 3 working, 1 waiting</span>
        <span className="text-(--faint)">Terminal</span>
      </div>
      {sessions.map((s) => (
        <div key={s.title} className="flex items-center gap-4 border-t border-(--border) px-4 py-[7px]">
          <span className={`size-1.5 shrink-0 rounded-full ${s.status === 'waiting' ? 'ring-2 ring-(--accent)' : 'bg-(--accent)'}`} />
          <span className="w-[220px] shrink-0 truncate font-medium">{s.title}</span>
          <span className="w-[230px] shrink-0 truncate font-mono text-[11px] text-(--faint)">
            {s.repo} · {s.branch}
          </span>
          <span className={`min-w-0 flex-1 truncate text-(--mute) ${serif ? 'font-serif text-[14px]' : ''}`}>{s.summary}</span>
          <span className={`shrink-0 font-mono text-[11px] ${s.status === 'waiting' ? 'text-(--accent)' : 'text-(--mute)'}`}>
            {s.status === 'waiting' ? 'needs you' : `${Math.round(s.progress * 100)}%`}
          </span>
        </div>
      ))}
    </div>
  )
}

export type DiffLine = [kind: ' ' | '+' | '-' | '@', text: string]

export function Diff({ lines, start = 1 }: { lines: DiffLine[]; start?: number }) {
  let n = start - 1
  return (
    <div className="font-mono text-[12px] leading-[21px]">
      {lines.map(([k, text], i) => {
        if (k !== '-' && k !== '@') n++
        return (
          <div
            key={i}
            className={`flex ${k === '+' ? 'bg-(--addbg)' : k === '-' ? 'bg-(--delbg)' : ''} ${k === '@' ? 'text-(--faint)' : ''}`}
          >
            <span className="w-12 shrink-0 select-none pr-3 text-right text-(--faint)">{k === '-' || k === '@' ? '' : n}</span>
            <span className={`w-5 shrink-0 ${k === '+' ? 'text-(--add)' : k === '-' ? 'text-(--del)' : ''}`}>{k === ' ' || k === '@' ? '' : k}</span>
            <span className="whitespace-pre">{text}</span>
          </div>
        )
      })}
    </div>
  )
}
