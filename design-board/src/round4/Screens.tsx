import { ChevronRight } from 'lucide-react'
import { implications, sessions } from '../data'
import { AgentsPanel, Shell, SideHead, Tabs, WorkspaceTree, codium } from '../round3/ide'
import PrDesk from '../round3/PrDesk'
import { C, Composer, FileTree, PinnedColumn, SessionDoc, TurnRail } from './parts'

function Crumb({ path }: { path: string[] }) {
  return (
    <div className="flex h-7 shrink-0 items-center gap-1.5 px-5 text-[11.5px] text-(--mute)">
      {path.map((p, i) => (
        <span key={p} className="flex items-center gap-1.5">
          {i > 0 && <ChevronRight size={10} className="text-(--faint)" />}
          {p}
        </span>
      ))}
    </div>
  )
}

/** M — File + session: your layout today, with the session as a clean document beside the file. */
export function FileAndSession() {
  return (
    <Shell
      t={codium}
      compact
      activity={0}
      sidebar={<FileTree active="house-rules.md" />}
      status={['home · main', 'Markdown · saved']}
      right={
        <aside className="flex w-[420px] shrink-0 flex-col border-l border-(--border)">
          <div className="flex h-9 shrink-0 items-center border-b border-(--border) bg-(--side) px-4">
            <span className="font-medium">Fix flaky auth test</span>
            <span className="ml-2 font-mono text-[10.5px] text-(--faint)">api-gateway · fix/auth-flake</span>
          </div>
          <div className="flex min-h-0 flex-1">
            <div className="min-w-0 flex-1 overflow-hidden px-5 pt-5">
              <SessionDoc size={12.5} />
            </div>
            <TurnRail />
          </div>
          <div className="p-3">
            <Composer />
          </div>
        </aside>
      }
    >
      <Tabs tabs={['house-rules.md', 'learned.md']} active={0} />
      <Crumb path={['home', 'house-rules.md', '# House rules']} />
      <div className="min-h-0 flex-1 overflow-hidden px-12 pt-6">
        <div className="mx-auto max-w-[520px] text-[13.5px] leading-[1.7]">
          <h1 className="border-b border-(--border) pb-2 text-[24px] font-semibold text-(--ink)">
            <span className="mr-2 text-(--faint)">#</span>House rules
          </h1>
          <div className="mt-4 rounded border-l-2 border-(--faint) bg-(--side) px-4 py-3 text-(--mute)">
            Loaded at the start of every session, in every repo. Keep it under 200 lines. Project nuances live in{' '}
            <C>projects/</C>, not here.
          </div>
          <h2 className="mt-6 text-[17px] font-semibold text-(--ink)">Tests</h2>
          <ul className="mt-2 list-disc space-y-1.5 pl-5">
            <li>
              <b className="font-semibold text-(--ink)">Tests never sleep</b> and never read the wall clock. Inject a clock.
            </li>
            <li>
              One behaviour per test. Name it after the behaviour, not the function: <C>TestSessionExpiry</C>.
            </li>
            <li>A flaky test is a bug. Fix it or delete it; never retry it.</li>
          </ul>
          <h2 className="mt-6 text-[17px] font-semibold text-(--ink)">Git</h2>
          <ul className="mt-2 list-disc space-y-1.5 pl-5">
            <li>
              Branch from <C>main</C>. Prefix with <C>feat/</C>, <C>fix/</C> or <C>chore/</C>.
            </li>
            <li>Never commit or push unless asked. Say what changed first.</li>
            <li>
              Rebase, don't merge <C>main</C> into a feature branch.
            </li>
          </ul>
          <h2 className="mt-6 text-[17px] font-semibold text-(--ink)">Writing</h2>
          <ul className="mt-2 list-disc space-y-1.5 pl-5">
            <li>Summary first, detail after. One sentence before any list.</li>
          </ul>
        </div>
      </div>
    </Shell>
  )
}

const outline: [n: string, text: string, time: string, sub: string[]][] = [
  ['1', 'The auth test fails randomly in CI…', '17:40', ['Reproduced · 31 runs', 'Found the race']],
  ['2', "Don't touch the middleware.", '18:05', ['Drafted two fixes']],
  ['3', 'Waiting: mock or retry?', '02:13', []],
]

/** N — Session as a document: opens in the editor like a file, with an outline to jump between turns. */
export function SessionAsFile() {
  return (
    <Shell
      t={codium}
      compact
      activity={1}
      status={['api-gateway · fix/auth-flake', '3 turns · 19 steps folded · 2 files changed, not committed']}
      right={<PinnedColumn />}
      sidebar={
        <>
          <SideHead extra="4">Sessions</SideHead>
          {sessions
            .slice()
            .reverse()
            .map((s, i) => (
              <div key={s.title} className={`flex items-center gap-2 px-4 py-[5px] ${i === 0 ? 'bg-(--sel) text-(--ink)' : 'text-(--mute)'}`}>
                <span className={`size-1.5 shrink-0 rounded-full ${s.status === 'waiting' ? 'ring-2 ring-(--accent)' : 'bg-(--accent)'}`} />
                <span className="truncate">{s.title}</span>
                <span className="ml-auto shrink-0 font-mono text-[10.5px] text-(--faint)">
                  {s.status === 'waiting' ? '' : `${Math.round(s.progress * 100)}%`}
                </span>
              </div>
            ))}

          <div className="mt-3 border-t border-(--border)" />
          <SideHead extra="jump to a turn">Outline</SideHead>
          {outline.map(([n, text, time, sub], i) => (
            <div key={n} className="px-4 py-1">
              <div className={`flex items-baseline gap-2 ${i === 2 ? 'text-(--accent)' : 'text-(--ink)'}`}>
                <span className="font-mono text-[10.5px] text-(--faint)">{n}</span>
                <span className="truncate">{text}</span>
                <span className="ml-auto shrink-0 font-mono text-[10.5px] text-(--faint)">{time}</span>
              </div>
              {sub.map((s) => (
                <div key={s} className="truncate py-0.5 pl-[18px] text-[11.5px] text-(--mute)">
                  {s}
                </div>
              ))}
            </div>
          ))}

          <div className="mt-auto border-t border-(--border)">
            <SideHead extra="2">Files changed</SideHead>
            <div className="space-y-1 px-4 pb-3 font-mono text-[11.5px] text-(--mute)">
              <div className="flex justify-between">
                auth/session_test.go <span><span className="text-(--add)">+9</span> <span className="text-(--del)">−3</span></span>
              </div>
              <div className="flex justify-between">
                auth/session.go <span className="text-(--add)">+4</span>
              </div>
            </div>
          </div>
        </>
      }
    >
      <Tabs tabs={['Fix flaky auth test', 'session_test.go']} active={0} />
      <Crumb path={['api-gateway', 'fix/auth-flake', 'turn 3 of 3']} />
      <div className="flex min-h-0 flex-1">
        <div className="min-w-0 flex-1 overflow-hidden px-12 pt-5">
          <div className="mx-auto max-w-[540px]">
            <SessionDoc />
          </div>
        </div>
        <TurnRail />
      </div>
      <div className="px-12 pb-4 pt-2">
        <div className="mx-auto max-w-[540px]">
          <Composer />
        </div>
      </div>
    </Shell>
  )
}

/** O — Catch-up: the home tab as a rendered document, agents in the bottom panel. */
export function CatchUpDoc() {
  return (
    <Shell
      t={codium}
      compact
      activity={3}
      sidebar={<WorkspaceTree active="home" />}
      panel={<AgentsPanel />}
      status={['home · main', '6 repos · 5 open PRs · synced 2 min ago']}
    >
      <Tabs tabs={['Catch-up', 'house-rules.md']} active={0} />
      <Crumb path={['home', 'Catch-up', 'Monday 23 November']} />
      <div className="min-h-0 flex-1 overflow-hidden px-12 pt-5">
        <div className="max-w-[700px] text-[13.5px] leading-[1.7]">
          <h1 className="border-b border-(--border) pb-2 text-[24px] font-semibold text-(--ink)">
            <span className="mr-2 text-(--faint)">#</span>Three things need you this morning
          </h1>
          <p className="mt-3 text-(--mute)">
            Away 14 hours. Six commits landed on <C>web-app</C> main, so your checkout branch drifted. The webhooks session
            finished three of four handlers on its own. The auth fix stopped at a question only you can answer.
          </p>
          <div className="mt-4">
            {implications.map((i, n) => (
              <div key={i.text} className={`flex items-center gap-3 rounded px-3 py-2 ${n === 0 ? 'bg-(--sel)' : ''}`}>
                <span className="font-mono text-[11px] text-(--accent)">{n + 1}</span>
                <span className="w-[280px] font-medium text-(--ink)">{i.text}</span>
                <span className="flex-1 text-[12px] text-(--mute)">{i.detail}</span>
                <button className={`rounded px-2.5 py-1 text-[12px] ${n === 0 ? 'bg-(--accent) font-medium text-(--bar)' : 'border border-(--border)'}`}>
                  {i.action}
                </button>
              </div>
            ))}
          </div>
        </div>
      </div>
    </Shell>
  )
}

/** P — PR desk in the same look. */
export function PrDeskDark() {
  return <PrDesk t={codium} compact />
}
