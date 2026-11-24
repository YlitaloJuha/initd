import { implications, sessions, teammates, wiki } from '../data'
import { CommandBar, Head, Key, TopBar, type Tone } from './shared'

const t: Tone = { ink: '#2b2620', mute: '#8a8173', faint: '#b3aa99', rule: '#ddd6c6', accent: '#b5562b' }
const keys = ['b', 'a', 'r']

/** E — Broadsheet: Paper leads. The letter stays, Ledger gives it rules, keys and a command bar. */
export default function Broadsheet() {
  return (
    <div className="flex h-full w-full flex-col bg-[#f5f1e8] font-sans text-[13px]" style={{ color: t.ink }}>
      <TopBar active="home" t={t} />

      <div className="flex min-h-0 flex-1">
        <main className="min-w-0 flex-1 px-14 pt-11">
          <div className="font-mono text-[11px] uppercase tracking-[0.14em]" style={{ color: t.mute }}>
            Monday 23 November · away 14 hours
          </div>
          <h1 className="mt-3 font-serif text-[42px] leading-[1.08] tracking-[-0.01em]">Three things need you this morning.</h1>
          <p className="mt-4 max-w-[640px] font-serif text-[18px] leading-[1.55] text-[#4a4338]">
            Six commits landed on <em>web-app</em> main overnight, so your checkout branch has drifted. The webhooks session
            finished three of four handlers on its own. The auth fix stopped at a question only you can answer.
          </p>

          <div className="mt-9">
            <Head t={t} n={3}>
              Needs you
            </Head>
            {implications.map((i, n) => (
              <div
                key={i.text}
                className={`flex items-center py-3.5 ${n === 0 ? '-mx-3 bg-[#ebe5d6] px-3' : ''}`}
                style={{ borderBottom: `1px solid ${t.rule}` }}
              >
                <span className="w-9 font-serif text-[19px] italic" style={{ color: t.accent }}>
                  {n + 1}
                </span>
                <span className="w-[330px] text-[14.5px] font-medium">{i.text}</span>
                <span className="flex-1 font-mono text-[12px]" style={{ color: t.mute }}>
                  {i.detail}
                </span>
                <Key t={t} k={keys[n]}>
                  {i.action.toLowerCase()}
                </Key>
              </div>
            ))}
          </div>

          <div className="mt-8">
            <Head t={t} n={3} soft>
              Working, nothing to do
            </Head>
            {sessions
              .filter((s) => s.status === 'working')
              .map((s) => (
                <div key={s.title} className="flex items-center py-3" style={{ borderBottom: `1px solid ${t.rule}` }}>
                  <span className="w-9">
                    <span className="inline-block size-1.5 rounded-full" style={{ background: t.accent }} />
                  </span>
                  <span className="w-[330px] truncate text-[14px]">{s.title}</span>
                  <span className="flex-1 truncate font-serif text-[14.5px] text-[#4a4338]">{s.summary}</span>
                  <span className="font-mono text-[12px]" style={{ color: t.mute }}>
                    {Math.round(s.progress * 100)}%
                  </span>
                </div>
              ))}
          </div>
        </main>

        <aside className="w-[340px] shrink-0 px-7 pt-11" style={{ borderLeft: `1px solid ${t.rule}` }}>
          <Head t={t} n={teammates.length} soft>
            Team branches
          </Head>
          {teammates.map((m) => (
            <div key={m.who} className="py-3" style={{ borderBottom: `1px solid ${t.rule}` }}>
              <div className="font-mono text-[11px]" style={{ color: t.mute }}>
                {m.who.toLowerCase()} · {m.branch}
              </div>
              <p className="mt-1 font-serif text-[15px] leading-snug text-[#4a4338]">{m.line}</p>
            </div>
          ))}

          <div className="mt-8">
            <Head t={t} soft>
              Home
            </Head>
            {wiki.map((w) => (
              <div key={w.name} className="flex justify-between py-1.5">
                <span className="text-[#5c5548]">{w.name}</span>
                <span className="font-mono text-[12px]" style={{ color: w.review ? t.accent : t.faint }}>
                  {w.review ? `${w.count} to review` : w.count}
                </span>
              </div>
            ))}
          </div>
        </aside>
      </div>

      <CommandBar t={t} text="rebase feat/checkout-redesign onto main" hint="↑↓ move · ⏎ open · ⌘K anything · ? keys" />
    </div>
  )
}
