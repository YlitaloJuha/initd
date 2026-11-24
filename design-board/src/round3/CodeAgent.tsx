import { ArrowUp, ChevronRight, Globe, Image, Pin, Quote } from 'lucide-react'
import { Diff, Shell, Tabs, WorkspaceTree, graphite, type DiffLine } from './ide'

const lines: DiffLine[] = [
  ['@', '@@ auth/session_test.go · TestSessionExpiry'],
  [' ', 'func TestSessionExpiry(t *testing.T) {'],
  ['-', '\ts := NewSession(user, 50*time.Millisecond)'],
  ['-', '\ttime.Sleep(40 * time.Millisecond)'],
  ['+', '\tclock := clocktest.New(start)'],
  ['+', '\ts := NewSession(user, 50*time.Millisecond, WithClock(clock))'],
  ['+', '\tclock.Advance(40 * time.Millisecond)'],
  [' ', ''],
  [' ', '\tif s.Expired() {'],
  [' ', '\t\tt.Fatalf("expected expired=false, got true")'],
  [' ', '\t}'],
  [' ', ''],
  ['-', '\ttime.Sleep(20 * time.Millisecond)'],
  ['+', '\tclock.Advance(20 * time.Millisecond)'],
  [' ', '\tif !s.Expired() {'],
  [' ', '\t\tt.Fatalf("expected expired=true, got false")'],
  [' ', '\t}'],
  [' ', '}'],
  [' ', ''],
  ['@', '@@ auth/session.go · NewSession'],
  ['+', '// WithClock replaces the wall clock. Tests only.'],
  ['+', 'func WithClock(c Clock) Option {'],
  ['+', '\treturn func(s *Session) { s.clock = c }'],
  ['+', '}'],
]

const pins = [
  [Quote, 'House rules', 'Tests never sleep and never read the wall clock.'],
  [Globe, 'ci.internal/runs/88213', 'FAIL auth/session · expected expired=false'],
  [Image, 'flake-rate.png', 'Failures per 100 runs, last 12 days'],
] as const

/** J — Split: code on the left, the session on the right, pinned context fixed above the conversation. */
export default function CodeAgent() {
  return (
    <Shell
      t={graphite}
      activity={1}
      sidebar={<WorkspaceTree active="fix/auth-flake" />}
      status={['api-gateway · fix/auth-flake', '2 files changed · not committed · Go']}
      right={
        <aside className="flex w-[372px] shrink-0 flex-col border-l border-(--border) bg-(--side)">
          <div className="flex h-9 shrink-0 items-center border-b border-(--border) px-4 font-medium">
            Fix flaky auth test
            <span className="ml-auto text-[11px] font-normal text-(--accent)">waiting for you</span>
          </div>

          <div className="border-b border-(--border) px-4 py-2.5">
            <div className="flex items-center gap-1.5 pb-1.5 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--faint)">
              <Pin size={10} /> Pinned
            </div>
            {pins.map(([Icon, name, text]) => (
              <div key={name} className="flex items-baseline gap-2 py-1">
                <Icon size={11} className="shrink-0 translate-y-0.5 text-(--mute)" />
                <span className="shrink-0 text-(--mute)">{name}</span>
                <span className="truncate text-[11.5px] text-(--faint)">{text}</span>
              </div>
            ))}
          </div>

          <div className="min-h-0 flex-1 overflow-hidden px-4 pt-4">
            <div className="text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--accent)">Summary</div>
            <p className="mt-1.5 text-[13px] leading-relaxed">
              The test fails about one run in thirty because token expiry is compared against the real clock. I drafted a fix
              that injects a fake clock. Nothing is committed.
            </p>

            <div className="mt-3 border-y border-(--border) py-1 text-[12px] text-(--mute)">
              {['Reproduced the failure · 31 runs', 'Read 6 files in auth/', 'Drafted the fix · 2 files'].map((s) => (
                <div key={s} className="flex items-center gap-1.5 py-1">
                  <ChevronRight size={12} className="text-(--faint)" /> {s}
                </div>
              ))}
            </div>

            <p className="mt-4 text-[13px] leading-relaxed">
              Should I keep this, or leave the real clock and retry instead? Your house rules prefer deterministic tests, so I
              lean towards the fake clock.
            </p>
            <div className="mt-3 flex gap-2">
              <button className="rounded bg-(--accent) px-3 py-1.5 text-[12px] font-medium text-(--bar)">Keep the fake clock</button>
              <button className="rounded border border-(--border) px-3 py-1.5 text-[12px]">Retry instead</button>
            </div>
          </div>

          <div className="p-3">
            <div className="flex items-center rounded-md border border-(--border) bg-(--bg) px-3 py-2.5 text-(--faint)">
              Reply…
              <span className="ml-auto flex size-5 items-center justify-center rounded bg-(--sel) text-(--mute)">
                <ArrowUp size={12} />
              </span>
            </div>
          </div>
        </aside>
      }
    >
      <Tabs tabs={['session_test.go', 'session.go']} active={0} />
      <div className="flex h-7 shrink-0 items-center gap-1.5 px-4 font-mono text-[11px] text-(--faint)">
        auth <ChevronRight size={10} /> session_test.go
        <span className="ml-auto font-sans">
          <span className="text-(--add)">+9</span> <span className="text-(--del)">−3</span> · proposed by Claude
        </span>
      </div>
      <div className="min-h-0 flex-1 overflow-hidden pt-1">
        <Diff lines={lines} start={41} />
      </div>
    </Shell>
  )
}
