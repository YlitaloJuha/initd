import { sessions } from '../data'
import { CommandBar, Head, TopBar, type Tone } from './shared'

const t: Tone = { ink: '#2b2620', mute: '#8a8173', faint: '#b3aa99', rule: '#ddd6c6', accent: '#b5562b' }

/** G — Marginalia: a session as a page. Index in the left margin, pinned context in the right. */
export default function Marginalia() {
  const active = sessions[3]
  return (
    <div className="flex h-full w-full flex-col bg-[#f5f1e8] font-sans text-[13px]" style={{ color: t.ink }}>
      <TopBar active="sessions" t={t} />

      <div className="flex min-h-0 flex-1">
        <aside className="w-[270px] shrink-0 px-6 pt-10" style={{ borderRight: `1px solid ${t.rule}` }}>
          <Head t={t} n={sessions.length} soft>
            Sessions
          </Head>
          {sessions
            .slice()
            .reverse()
            .map((s) => (
              <div
                key={s.title}
                className={`py-3 ${s === active ? '-mx-3 bg-[#ebe5d6] px-3' : ''}`}
                style={{ borderBottom: `1px solid ${t.rule}` }}
              >
                <div className="flex items-baseline justify-between gap-2">
                  <span className={`truncate text-[13.5px] ${s === active ? 'font-medium' : ''}`}>{s.title}</span>
                  <span className="shrink-0 font-mono text-[11px]" style={{ color: s.status === 'waiting' ? t.accent : t.mute }}>
                    {s.status === 'waiting' ? 'needs you' : `${Math.round(s.progress * 100)}%`}
                  </span>
                </div>
                <div className="mt-0.5 font-mono text-[10.5px]" style={{ color: t.faint }}>
                  {s.repo} · {s.branch}
                </div>
              </div>
            ))}
        </aside>

        <main className="min-w-0 flex-1 px-14 pt-10">
          <div className="mx-auto max-w-[540px]">
            <div className="font-mono text-[11px] uppercase tracking-[0.14em]" style={{ color: t.mute }}>
              api-gateway · fix/auth-flake · paused 02:13
            </div>
            <h1 className="mt-3 font-serif text-[36px] leading-[1.1] tracking-[-0.01em]">{active.title}</h1>
            <p className="mt-4 font-serif text-[17.5px] leading-[1.6] text-[#4a4338]">
              The test fails about one run in thirty because token expiry is compared against the real clock. I reproduced it,
              found the race in <span className="font-mono text-[14px]">session_test.go</span>, and drafted both fixes. Neither
              is committed.
            </p>

            <div className="mt-7">
              <Head t={t} n="3 steps, folded" soft>
                Transcript
              </Head>
              {['Reproduced the failure · 31 runs', 'Read 6 files in auth/', 'Drafted two fixes · 2 files changed'].map((s, i) => (
                <div key={s} className="flex py-2.5 font-mono text-[12px]" style={{ borderBottom: `1px solid ${t.rule}`, color: t.mute }}>
                  <span className="w-8" style={{ color: t.faint }}>
                    {i + 1}
                  </span>
                  {s}
                  <span className="ml-auto" style={{ color: t.faint }}>
                    ⏎ unfold
                  </span>
                </div>
              ))}
            </div>

            <div className="mt-8 py-5" style={{ borderTop: `2px solid ${t.ink}`, borderBottom: `1px solid ${t.ink}` }}>
              <div className="font-mono text-[11px] font-semibold uppercase tracking-[0.16em]" style={{ color: t.accent }}>
                Waiting for you
              </div>
              <p className="mt-2 font-serif text-[19px] leading-[1.45]">
                Should I mock the clock, or keep the real clock and retry? Your house rules prefer deterministic tests, so I
                lean towards mocking.
              </p>
              <div className="mt-4 flex gap-6 font-mono text-[12.5px]">
                <span className="px-3 py-1.5 text-[#f5f1e8]" style={{ background: t.ink }}>
                  [1] mock the clock
                </span>
                <span className="py-1.5" style={{ color: t.mute }}>
                  <span style={{ color: t.ink }}>[2]</span> retry instead
                </span>
              </div>
            </div>
          </div>
        </main>

        <aside className="w-[300px] shrink-0 px-6 pt-10" style={{ borderLeft: `1px solid ${t.rule}` }}>
          <Head t={t} n="stays put" soft>
            Pinned
          </Head>

          <div className="py-4" style={{ borderBottom: `1px solid ${t.rule}` }}>
            <div className="font-mono text-[10.5px]" style={{ color: t.faint }}>
              quote · house rules
            </div>
            <p className="mt-1.5 font-serif text-[17px] italic leading-snug">“Tests never sleep and never read the wall clock.”</p>
          </div>

          <div className="py-4" style={{ borderBottom: `1px solid ${t.rule}` }}>
            <div className="font-mono text-[10.5px]" style={{ color: t.faint }}>
              browser · ci.internal/runs/88213
            </div>
            <div className="mt-2 space-y-1 font-mono text-[11px] leading-relaxed" style={{ color: t.mute }}>
              <div>ok &nbsp; auth/token &nbsp; 0.41s</div>
              <div style={{ color: t.accent }}>FAIL auth/session &nbsp; 1.92s</div>
              <div style={{ color: t.faint }}>expected expired=false, got true</div>
              <div>ok &nbsp; auth/middleware &nbsp; 0.77s</div>
            </div>
          </div>

          <div className="py-4">
            <div className="font-mono text-[10.5px]" style={{ color: t.faint }}>
              image · flake-rate.png
            </div>
            <div className="mt-3 flex h-[110px] items-end gap-1.5" style={{ borderBottom: `1px solid ${t.ink}` }}>
              {[18, 22, 15, 30, 26, 44, 38, 61, 52, 70, 64, 82].map((h, i) => (
                <span key={i} className="flex-1" style={{ height: `${h}%`, background: i > 8 ? t.accent : t.faint }} />
              ))}
            </div>
          </div>
        </aside>
      </div>

      <CommandBar t={t} text="mock the clock, and add a note to the wiki about it" hint="1 2 answer · ⏎ send · ⌘P pin · ⌘K anything" />
    </div>
  )
}
