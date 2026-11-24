import { ArrowUp, ChevronDown, ChevronRight, GitBranch, Globe, House, Image, Pin, Quote } from 'lucide-react'
import { Lights } from '../Frame'
import { areas, sessions } from '../data'

const dot = { working: 'bg-[#e0a84e]', waiting: 'bg-[#f2f3f5]', done: 'bg-[#3a3f48]', idle: 'bg-transparent' }

/** B — Night Desk: three panes. Workspace tree, one session, pinned context. */
export default function Desk() {
  const active = sessions[3]
  return (
    <div className="flex h-full w-full flex-col bg-[#131519] font-sans text-[13px] text-[#c9cdd4]">
      <div className="flex h-11 shrink-0 items-center gap-4 border-b border-[#23272e] px-4">
        <Lights muted />
        <div className="flex items-center gap-2 text-[#7d8590]">
          <House size={13} /> home <span className="text-[#3a3f48]">/</span> api-gateway <span className="text-[#3a3f48]">/</span>
          <span className="text-[#c9cdd4]">fix/auth-flake</span>
        </div>
        <div className="ml-auto flex items-center gap-4 text-[12px] text-[#7d8590]">
          <span className="flex items-center gap-2">
            <span className="size-1.5 rounded-full bg-[#e0a84e]" />3 agents working
          </span>
          <span className="flex items-center gap-2 text-[#f2f3f5]">
            <span className="size-1.5 rounded-full bg-[#f2f3f5]" />1 waiting for you
          </span>
        </div>
      </div>

      <div className="flex min-h-0 flex-1">
        <aside className="w-[264px] shrink-0 overflow-hidden border-r border-[#23272e] py-4">
          <div className="mx-3 flex items-center gap-2 rounded-md px-2 py-1.5 text-[#9aa1ab]">
            <House size={14} /> Home
          </div>
          {areas.map((a) => (
            <div key={a.name} className="mt-4">
              <div className="px-5 pb-1 text-[10.5px] font-medium uppercase tracking-[0.12em] text-[#5b626d]">{a.name}</div>
              {a.repos.map((r) => {
                const mine = sessions.filter((s) => s.repo === r.name)
                return (
                  <div key={r.name}>
                    <div className="mx-3 flex items-center gap-1.5 rounded-md px-2 py-1.5 text-[#9aa1ab]">
                      {mine.length ? <ChevronDown size={12} /> : <ChevronRight size={12} className="text-[#3a3f48]" />}
                      {r.name}
                    </div>
                    {mine.map((s) => (
                      <div
                        key={s.title}
                        className={`mx-3 ml-8 rounded-md px-2 py-1.5 ${s === active ? 'bg-[#1e2228] text-[#f2f3f5]' : 'text-[#7d8590]'}`}
                      >
                        <div className="flex items-center gap-2">
                          <span className={`size-1.5 shrink-0 rounded-full ${dot[s.status]}`} />
                          <span className="truncate">{s.title}</span>
                        </div>
                        <div className="mt-0.5 flex items-center gap-1 pl-3.5 font-mono text-[10.5px] text-[#5b626d]">
                          <GitBranch size={10} /> {s.branch}
                        </div>
                      </div>
                    ))}
                  </div>
                )
              })}
            </div>
          ))}
        </aside>

        <main className="flex min-w-0 flex-1 flex-col">
          <div className="flex-1 overflow-hidden px-12 pt-9">
            <div className="mx-auto max-w-[560px]">
              <h1 className="text-[22px] font-semibold tracking-[-0.01em] text-[#f2f3f5]">{active.title}</h1>
              <div className="mt-1 text-[12px] text-[#7d8590]">Started yesterday 17:40 · paused 02:13 with a question</div>

              <div className="mt-6 rounded-lg border border-[#23272e] bg-[#181b20] p-5">
                <div className="text-[10.5px] font-medium uppercase tracking-[0.12em] text-[#e0a84e]">Summary</div>
                <p className="mt-2 text-[14px] leading-relaxed text-[#dfe2e7]">
                  The test fails about 1 run in 30 because the token expiry is compared against the real clock. I reproduced it,
                  found the race in <span className="font-mono text-[12.5px] text-[#e0a84e]">session_test.go</span>, and drafted
                  both fixes. Neither is committed.
                </p>
              </div>

              <div className="mt-3 space-y-px text-[12.5px] text-[#7d8590]">
                {['Reproduced the failure · 31 runs', 'Read 6 files in auth/', 'Drafted two fixes · 2 files changed'].map((t) => (
                  <div key={t} className="flex items-center gap-2 rounded-md px-2 py-1.5">
                    <ChevronRight size={12} className="text-[#3a3f48]" /> {t}
                    <span className="ml-auto text-[11px] text-[#3a3f48]">transcript folded</span>
                  </div>
                ))}
              </div>

              <div className="mt-5 rounded-lg border border-[#3a3f48] bg-[#1a1d22] p-5">
                <div className="flex items-center gap-2 text-[10.5px] font-medium uppercase tracking-[0.12em] text-[#f2f3f5]">
                  <span className="size-1.5 rounded-full bg-[#f2f3f5]" /> Waiting for you
                </div>
                <p className="mt-2 text-[14px] leading-relaxed text-[#dfe2e7]">
                  Should I mock the clock, or keep the real clock and retry? Your house rules prefer deterministic tests, so I
                  lean towards mocking.
                </p>
                <div className="mt-4 flex gap-2">
                  <button className="rounded-md bg-[#e0a84e] px-3.5 py-1.5 text-[12.5px] font-medium text-[#131519]">Mock the clock</button>
                  <button className="rounded-md border border-[#3a3f48] px-3.5 py-1.5 text-[12.5px] text-[#c9cdd4]">Retry instead</button>
                </div>
              </div>
            </div>
          </div>

          <div className="px-12 pb-6">
            <div className="mx-auto flex max-w-[560px] items-center rounded-lg border border-[#23272e] bg-[#181b20] px-4 py-3 text-[#5b626d]">
              Reply to this session…
              <span className="ml-auto flex size-6 items-center justify-center rounded-md bg-[#23272e] text-[#7d8590]">
                <ArrowUp size={13} />
              </span>
            </div>
          </div>
        </main>

        <aside className="w-[312px] shrink-0 border-l border-[#23272e] p-4">
          <div className="flex items-center gap-2 px-1 pb-3 text-[10.5px] font-medium uppercase tracking-[0.12em] text-[#5b626d]">
            <Pin size={11} /> Pinned · stays here while you scroll
          </div>

          <div className="overflow-hidden rounded-lg border border-[#23272e] bg-[#181b20]">
            <div className="flex items-center gap-2 border-b border-[#23272e] px-3 py-2 text-[11.5px] text-[#7d8590]">
              <Globe size={12} /> ci.internal/runs/88213
            </div>
            <div className="space-y-1.5 p-3 font-mono text-[10.5px] leading-relaxed">
              <div className="text-[#7d8590]">ok &nbsp; auth/token &nbsp; 0.41s</div>
              <div className="text-[#e58a7b]">FAIL auth/session &nbsp; 1.92s</div>
              <div className="text-[#5b626d]">expected expired=false, got true</div>
              <div className="text-[#7d8590]">ok &nbsp; auth/middleware &nbsp; 0.77s</div>
            </div>
          </div>

          <div className="mt-3 rounded-lg border border-[#23272e] bg-[#181b20] p-3">
            <div className="flex items-center gap-2 text-[11.5px] text-[#7d8590]">
              <Quote size={12} /> From house rules
            </div>
            <p className="mt-2 border-l-2 border-[#e0a84e] pl-3 text-[13px] leading-relaxed text-[#dfe2e7]">
              Tests never sleep and never read the wall clock.
            </p>
          </div>

          <div className="mt-3 overflow-hidden rounded-lg border border-[#23272e] bg-[#181b20]">
            <div className="flex items-center gap-2 px-3 py-2 text-[11.5px] text-[#7d8590]">
              <Image size={12} /> flake-rate.png
            </div>
            <div className="flex h-[120px] items-end gap-1.5 bg-[#15181c] px-4 pb-4">
              {[18, 22, 15, 30, 26, 44, 38, 61, 52, 70, 64, 82].map((h, i) => (
                <span key={i} className="flex-1 rounded-sm bg-[#e0a84e]" style={{ height: `${h}%`, opacity: 0.35 + i * 0.05 }} />
              ))}
            </div>
          </div>
        </aside>
      </div>
    </div>
  )
}
