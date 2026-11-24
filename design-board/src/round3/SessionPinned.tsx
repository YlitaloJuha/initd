import { ArrowUp, ChevronRight, Globe, Image, Pin, Quote } from 'lucide-react'
import { Shell, Tabs, WorkspaceTree, ember } from './ide'

/** L — Reader: the IDE frame with the editor swapped for a readable session and a pinned column. */
export default function SessionPinned() {
  return (
    <Shell
      t={ember}
      activity={3}
      sidebar={<WorkspaceTree active="fix/auth-flake" />}
      status={['api-gateway · fix/auth-flake', 'paused 02:13 · 2 files changed · not committed']}
      right={
        <aside className="w-[296px] shrink-0 border-l border-(--border) bg-(--side)">
          <div className="flex h-9 items-center gap-1.5 border-b border-(--border) px-4 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--mute)">
            <Pin size={11} /> Pinned
            <span className="ml-auto font-normal normal-case tracking-normal text-(--faint)">stays while you scroll</span>
          </div>

          <div className="border-b border-(--border) p-4">
            <div className="flex items-center gap-1.5 text-[11px] text-(--mute)">
              <Quote size={11} /> House rules
            </div>
            <p className="mt-2 font-serif text-[16px] italic leading-snug">“Tests never sleep and never read the wall clock.”</p>
          </div>

          <div className="border-b border-(--border) p-4">
            <div className="flex items-center gap-1.5 text-[11px] text-(--mute)">
              <Globe size={11} /> ci.internal/runs/88213
            </div>
            <div className="mt-2 space-y-0.5 font-mono text-[11px] leading-relaxed text-(--mute)">
              <div>ok &nbsp; auth/token &nbsp; 0.41s</div>
              <div className="text-(--del)">FAIL auth/session &nbsp; 1.92s</div>
              <div className="text-(--faint)">expected expired=false, got true</div>
              <div>ok &nbsp; auth/middleware &nbsp; 0.77s</div>
            </div>
          </div>

          <div className="p-4">
            <div className="flex items-center gap-1.5 text-[11px] text-(--mute)">
              <Image size={11} /> flake-rate.png
            </div>
            <div className="mt-3 flex h-[104px] items-end gap-1.5 border-b border-(--mute)">
              {[18, 22, 15, 30, 26, 44, 38, 61, 52, 70, 64, 82].map((h, i) => (
                <span key={i} className={`flex-1 ${i > 8 ? 'bg-(--accent)' : 'bg-(--faint)'}`} style={{ height: `${h}%` }} />
              ))}
            </div>
          </div>
        </aside>
      }
    >
      <Tabs tabs={['Fix flaky auth test', 'Catch-up']} active={0} />
      <div className="min-h-0 flex-1 overflow-hidden px-12 pt-8">
        <div className="mx-auto max-w-[560px]">
          <h1 className="font-serif text-[30px] leading-[1.1] tracking-[-0.01em]">Fix flaky auth test</h1>
          <p className="mt-3 font-serif text-[16.5px] leading-[1.6] text-[#bdb5a4]">
            The test fails about one run in thirty because token expiry is compared against the real clock. I reproduced it,
            found the race in <span className="font-mono text-[13px] text-(--ink)">session_test.go</span>, and drafted both
            fixes. Neither is committed.
          </p>

          <div className="mt-6 border-t border-(--border)">
            {[
              ['Reproduced the failure', '31 runs'],
              ['Read 6 files', 'auth/'],
              ['Drafted two fixes', '2 files changed'],
            ].map(([what, detail]) => (
              <div key={what} className="flex items-center gap-2 border-b border-(--border) py-2 text-(--mute)">
                <ChevronRight size={12} className="text-(--faint)" />
                {what}
                <span className="font-mono text-[11px] text-(--faint)">{detail}</span>
                <span className="ml-auto font-mono text-[10.5px] text-(--faint)">folded</span>
              </div>
            ))}
          </div>

          <div className="mt-7 border-l-2 border-(--accent) pl-5">
            <div className="text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--accent)">Waiting for you</div>
            <p className="mt-1.5 font-serif text-[18px] leading-[1.45]">
              Should I mock the clock, or keep the real clock and retry? Your house rules prefer deterministic tests, so I lean
              towards mocking.
            </p>
            <div className="mt-4 flex gap-2">
              <button className="rounded bg-(--accent) px-3 py-1.5 text-[12px] font-medium text-(--bar)">
                Mock the clock <span className="ml-1 font-mono opacity-60">1</span>
              </button>
              <button className="rounded border border-(--border) px-3 py-1.5 text-[12px]">
                Retry instead <span className="ml-1 font-mono text-(--faint)">2</span>
              </button>
              <button className="px-3 py-1.5 text-[12px] text-(--mute)">Show both diffs</button>
            </div>
          </div>
        </div>
      </div>
      <div className="px-12 pb-5">
        <div className="mx-auto flex max-w-[560px] items-center rounded-md border border-(--border) bg-(--side) px-3.5 py-2.5 text-(--faint)">
          Reply to this session…
          <span className="ml-auto flex size-5 items-center justify-center rounded bg-(--sel) text-(--mute)">
            <ArrowUp size={12} />
          </span>
        </div>
      </div>
    </Shell>
  )
}
