import { implications } from '../data'
import { AgentsPanel, Shell, Tabs, WorkspaceTree, paper } from './ide'

const keys = ['B', 'A', 'R']

/** I — Workbench: a plain IDE frame where the catch-up is simply the first tab. */
export default function HomeTab() {
  return (
    <Shell
      t={paper}
      activity={0}
      sidebar={<WorkspaceTree active="home" />}
      panel={<AgentsPanel serif />}
      status={['home · main', '6 repos · 5 open PRs · synced 2 min ago']}
    >
      <Tabs tabs={['Catch-up', 'Fix flaky auth test', '#487 Checkout redesign']} active={0} />
      <div className="min-h-0 flex-1 overflow-hidden px-12 pt-8">
        <div className="max-w-[720px]">
          <div className="font-mono text-[10.5px] uppercase tracking-[0.12em] text-(--mute)">Monday 23 November · away 14 hours</div>
          <h1 className="mt-2 font-serif text-[32px] leading-[1.1] tracking-[-0.01em]">Three things need you this morning.</h1>
          <p className="mt-3 font-serif text-[16.5px] leading-[1.55] text-(--mute)">
            Six commits landed on <em>web-app</em> main overnight, so your checkout branch has drifted. The webhooks session
            finished three of four handlers on its own. The auth fix stopped at a question only you can answer.
          </p>

          <div className="mt-6 border-t border-(--ink)">
            {implications.map((i, n) => (
              <div key={i.text} className={`flex items-center border-b border-(--border) py-2.5 ${n === 0 ? '-mx-3 bg-(--sel) px-3' : ''}`}>
                <span className="w-7 font-serif text-[17px] italic text-(--accent)">{n + 1}</span>
                <span className="w-[290px] text-[13.5px] font-medium">{i.text}</span>
                <span className="flex-1 font-mono text-[11.5px] text-(--mute)">{i.detail}</span>
                <span className="font-mono text-[11.5px] text-(--mute)">
                  {i.action} <span className="ml-1 rounded border border-(--border) bg-(--bg) px-1 text-(--ink)">{keys[n]}</span>
                </span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </Shell>
  )
}
