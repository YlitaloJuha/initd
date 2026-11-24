import { implications, myPrs, reviewPrs, sessions, teammates } from '../data'
import { CommandBar, Head, Key, TopBar, type Tone } from './shared'

const t: Tone = { ink: '#ece5d6', mute: '#958d7d', faint: '#5f594e', rule: '#2e2a24', accent: '#e58a5a' }
const keys = ['b', 'a', 'r']

/** H — Evening Edition: the same blend in dark ink, laid out as three newspaper columns. */
export default function Evening() {
  return (
    <div className="flex h-full w-full flex-col bg-[#171512] font-sans text-[13px]" style={{ color: t.ink }}>
      <TopBar active="home" t={t} />

      <div className="min-h-0 flex-1 px-12 pt-10">
        <div className="flex items-end justify-between pb-6" style={{ borderBottom: `3px double ${t.ink}` }}>
          <div>
            <div className="font-mono text-[11px] uppercase tracking-[0.14em]" style={{ color: t.mute }}>
              Monday 23 November · away 14 hours
            </div>
            <h1 className="mt-3 font-serif text-[44px] leading-[1.05] tracking-[-0.01em]">Three things need you this morning.</h1>
          </div>
          <p className="w-[380px] pb-1 font-serif text-[16px] leading-[1.5]" style={{ color: '#b8b09f' }}>
            Six commits landed on <em>web-app</em> main overnight. One branch drifted, one session stopped at a question, and
            the rest carried on without you.
          </p>
        </div>

        <div className="grid grid-cols-3">
          <section className="pr-8 pt-6">
            <Head t={t} n={3}>
              Needs you
            </Head>
            {implications.map((i, n) => (
              <div key={i.text} className="py-4" style={{ borderBottom: `1px solid ${t.rule}` }}>
                <div className="flex gap-3">
                  <span className="font-serif text-[19px] italic leading-none" style={{ color: t.accent }}>
                    {n + 1}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="font-serif text-[18px] leading-snug">{i.text}</div>
                    <div className="mt-1.5 flex items-baseline justify-between">
                      <span className="font-mono text-[11.5px]" style={{ color: t.mute }}>
                        {i.detail}
                      </span>
                      <Key t={t} k={keys[n]}>
                        {i.action.toLowerCase()}
                      </Key>
                    </div>
                  </div>
                </div>
              </div>
            ))}
          </section>

          <section className="px-8 pt-6" style={{ borderLeft: `1px solid ${t.rule}`, borderRight: `1px solid ${t.rule}` }}>
            <Head t={t} n="3 working · 1 waiting">
              Agents
            </Head>
            {sessions.map((s) => (
              <div key={s.title} className="py-3.5" style={{ borderBottom: `1px solid ${t.rule}` }}>
                <div className="flex items-baseline justify-between gap-3">
                  <span className="truncate text-[14px] font-medium">{s.title}</span>
                  <span className="shrink-0 font-mono text-[11.5px]" style={{ color: s.status === 'waiting' ? t.accent : t.mute }}>
                    {s.status === 'waiting' ? 'needs you' : `${Math.round(s.progress * 100)}%`}
                  </span>
                </div>
                <div className="mt-1 truncate font-serif text-[14.5px]" style={{ color: '#b8b09f' }}>
                  {s.summary}
                </div>
                <div className="mt-2.5 h-px" style={{ background: t.rule }}>
                  <div className="h-px" style={{ width: `${s.progress * 100}%`, background: s.status === 'waiting' ? t.accent : t.ink }} />
                </div>
              </div>
            ))}
          </section>

          <section className="pl-8 pt-6">
            <Head t={t} n={myPrs.length + reviewPrs.length}>
              PR desk
            </Head>
            {[...myPrs, ...reviewPrs].slice(0, 4).map((p) => (
              <div key={p.n} className="flex items-baseline gap-3 py-2.5" style={{ borderBottom: `1px solid ${t.rule}` }}>
                <span className="font-mono text-[11.5px]" style={{ color: t.faint }}>
                  #{p.n}
                </span>
                <span className="min-w-0 flex-1 truncate text-[13.5px]">{p.title}</span>
                <span className="font-mono text-[11.5px]" style={{ color: p.tone === 'bad' ? t.accent : t.mute }}>
                  {p.state.toLowerCase()}
                </span>
              </div>
            ))}

            <div className="mt-6">
              <Head t={t} n={teammates.length}>
                Team branches
              </Head>
              {teammates.slice(0, 2).map((m) => (
                <div key={m.who} className="py-3" style={{ borderBottom: `1px solid ${t.rule}` }}>
                  <div className="font-mono text-[11px]" style={{ color: t.mute }}>
                    {m.who.toLowerCase()} · {m.branch}
                  </div>
                  <p className="mt-1 font-serif text-[14.5px] leading-snug" style={{ color: '#b8b09f' }}>
                    {m.line}
                  </p>
                </div>
              ))}
            </div>
          </section>
        </div>
      </div>

      <CommandBar t={t} text="rebase feat/checkout-redesign onto main" hint="↑↓ move · ⏎ open · ⌘K anything · ? keys" />
    </div>
  )
}
