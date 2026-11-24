import { myPrs, reviewPrs, sessions, teammates } from '../data'

const tone: Record<string, string> = { ok: 'text-[#1a1a1a]', bad: 'text-[#d9431e]', wait: 'text-[#8c8a84]' }
const tabs = ['home', 'main', 'sessions', 'team', 'wiki']

function Head({ children, n }: { children: string; n: number }) {
  return (
    <div className="flex items-baseline gap-3 border-b border-[#1a1a1a] pb-2">
      <span className="text-[11px] font-semibold uppercase tracking-[0.16em]">{children}</span>
      <span className="text-[11px] text-[#8c8a84]">{n}</span>
    </div>
  )
}

/** C — Ledger: keyboard-first, one typeface, main as a PR desk. */
export default function Ledger() {
  return (
    <div className="flex h-full w-full flex-col bg-[#fbfaf7] font-mono text-[12.5px] text-[#1a1a1a]">
      <div className="flex h-11 shrink-0 items-center border-b border-[#1a1a1a] px-6">
        <span className="font-semibold">initd</span>
        <div className="ml-10 flex gap-6">
          {tabs.map((t, i) => (
            <span key={t} className={t === 'main' ? 'font-semibold underline decoration-[#d9431e] decoration-2 underline-offset-[14px]' : 'text-[#8c8a84]'}>
              <span className="mr-1.5 text-[10.5px] text-[#b9b6ae]">{i + 1}</span>
              {t}
            </span>
          ))}
        </div>
        <span className="ml-auto text-[#8c8a84]">3 working · 1 waiting</span>
      </div>

      <div className="flex min-h-0 flex-1">
        <main className="min-w-0 flex-1 px-10 pt-9">
          <div className="flex items-baseline justify-between">
            <h1 className="font-sans text-[28px] font-semibold tracking-[-0.02em]">PR desk</h1>
            <span className="text-[#8c8a84]">6 repos · 5 open · 1 conflict</span>
          </div>

          <div className="mt-8">
            <Head n={myPrs.length}>Yours</Head>
            {myPrs.map((p, i) => (
              <div key={p.n} className={`flex items-center border-b border-[#e6e3db] py-3 ${i === 1 ? '-mx-3 bg-[#f1eee6] px-3' : ''}`}>
                <span className="w-14 text-[#8c8a84]">#{p.n}</span>
                <span className="w-[300px] truncate font-sans text-[14px] font-medium">{p.title}</span>
                <span className="w-36 text-[#8c8a84]">{p.repo}</span>
                <span className={`flex-1 ${tone[p.tone]}`}>{p.state}</span>
                <span className="text-[#8c8a84]">{p.tone === 'bad' ? '[f] fix with Claude' : p.tone === 'ok' ? '[m] merge' : ''}</span>
              </div>
            ))}
          </div>

          <div className="mt-9">
            <Head n={reviewPrs.length}>To review</Head>
            {reviewPrs.map((p) => (
              <div key={p.n} className="flex items-center border-b border-[#e6e3db] py-3">
                <span className="w-14 text-[#8c8a84]">#{p.n}</span>
                <span className="w-[300px] truncate font-sans text-[14px] font-medium">{p.title}</span>
                <span className="w-36 text-[#8c8a84]">{p.repo}</span>
                <span className="flex-1 text-[#8c8a84]">
                  {p.who} · {p.state}
                </span>
                <span className="text-[#8c8a84]">[r] review</span>
              </div>
            ))}
          </div>

          <div className="mt-9">
            <Head n={1}>Needs a rebase</Head>
            <div className="flex items-center border-b border-[#e6e3db] py-3">
              <span className="w-14 text-[#d9431e]">!</span>
              <span className="w-[300px] truncate">feat/checkout-redesign</span>
              <span className="w-36 text-[#8c8a84]">web-app</span>
              <span className="flex-1 text-[#8c8a84]">6 commits behind main</span>
              <span className="text-[#8c8a84]">[b] rebase</span>
            </div>
          </div>
        </main>

        <aside className="w-[380px] shrink-0 border-l border-[#1a1a1a] px-7 pt-9">
          <Head n={3}>Agents</Head>
          {sessions.map((s) => (
            <div key={s.title} className="border-b border-[#e6e3db] py-3">
              <div className="flex items-baseline justify-between gap-3">
                <span className="truncate font-sans text-[13.5px] font-medium">{s.title}</span>
                <span className={s.status === 'waiting' ? 'shrink-0 text-[#d9431e]' : 'shrink-0 text-[#8c8a84]'}>
                  {s.status === 'waiting' ? 'needs you' : `${Math.round(s.progress * 100)}%`}
                </span>
              </div>
              <div className="mt-2 h-px bg-[#e6e3db]">
                <div className={`h-px ${s.status === 'waiting' ? 'bg-[#d9431e]' : 'bg-[#1a1a1a]'}`} style={{ width: `${s.progress * 100}%` }} />
              </div>
            </div>
          ))}

          <div className="mt-9">
            <Head n={teammates.length}>Team branches</Head>
            {teammates.map((t) => (
              <div key={t.who} className="border-b border-[#e6e3db] py-3">
                <div className="text-[11px] text-[#8c8a84]">
                  {t.who.toLowerCase()} · {t.branch}
                </div>
                <div className="mt-1 font-sans text-[13px] leading-snug">{t.line}</div>
              </div>
            ))}
          </div>
        </aside>
      </div>

      <div className="flex h-12 shrink-0 items-center border-t border-[#1a1a1a] px-6">
        <span className="text-[#d9431e]">›</span>
        <span className="ml-3">fix the conflict on #487 and tell me what you changed</span>
        <span className="ml-0.5 inline-block h-4 w-[7px] bg-[#1a1a1a]" />
        <span className="ml-auto text-[#8c8a84]">↑↓ move · ⏎ open · ⌘K anything · ? keys</span>
      </div>
    </div>
  )
}
