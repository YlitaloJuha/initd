import { areas, myPrs, reviewPrs } from '../data'
import { CommandBar, Head, Key, TopBar, type Tone } from './shared'

const t: Tone = { ink: '#1a1a1a', mute: '#85827a', faint: '#b9b6ae', rule: '#e3dfd4', accent: '#d9431e' }
const toneColor: Record<string, string> = { ok: t.ink, bad: t.accent, wait: t.mute }

/** F — Register: Ledger leads. Same rows and keys, with a written summary on top and beside the selection. */
export default function Register() {
  return (
    <div className="flex h-full w-full flex-col bg-[#faf8f2] font-mono text-[12.5px]" style={{ color: t.ink }}>
      <TopBar active="main" t={t} />

      <div className="flex min-h-0 flex-1">
        <aside className="w-[176px] shrink-0 px-6 pt-10" style={{ borderRight: `1px solid ${t.rule}` }}>
          <div className="font-semibold">all repos</div>
          {areas.map((a) => (
            <div key={a.name} className="mt-6">
              <div className="pb-1.5 text-[10.5px] uppercase tracking-[0.14em]" style={{ color: t.faint }}>
                {a.name}
              </div>
              {a.repos.map((r) => (
                <div key={r.name} className="py-1" style={{ color: t.mute }}>
                  {r.name}
                </div>
              ))}
            </div>
          ))}
        </aside>

        <main className="min-w-0 flex-1 px-10 pt-9">
          <h1 className="font-serif text-[38px] leading-[1.1] tracking-[-0.01em]">One conflict, one ready to merge.</h1>
          <p className="mt-2 font-serif text-[17px] text-[#55524a]">Two reviews are waiting on you; the oldest since yesterday.</p>

          <div className="mt-8">
            <Head t={t} n={myPrs.length}>
              Yours
            </Head>
            {myPrs.map((p, i) => (
              <div
                key={p.n}
                className={`flex items-center py-3 ${i === 1 ? '-mx-3 bg-[#efebe0] px-3' : ''}`}
                style={{ borderBottom: `1px solid ${t.rule}` }}
              >
                <span className="w-14" style={{ color: t.mute }}>
                  #{p.n}
                </span>
                <span className="w-[230px] truncate font-sans text-[14px] font-medium">{p.title}</span>
                <span className="w-28" style={{ color: t.mute }}>
                  {p.repo}
                </span>
                <span className="flex-1" style={{ color: toneColor[p.tone] }}>
                  {p.state}
                </span>
                {p.tone === 'bad' && <Key t={t} k="f">fix</Key>}
                {p.tone === 'ok' && <Key t={t} k="m">merge</Key>}
              </div>
            ))}
          </div>

          <div className="mt-8">
            <Head t={t} n={reviewPrs.length}>
              To review
            </Head>
            {reviewPrs.map((p) => (
              <div key={p.n} className="flex items-center py-3" style={{ borderBottom: `1px solid ${t.rule}` }}>
                <span className="w-14" style={{ color: t.mute }}>
                  #{p.n}
                </span>
                <span className="w-[230px] truncate font-sans text-[14px] font-medium">{p.title}</span>
                <span className="w-28" style={{ color: t.mute }}>
                  {p.repo}
                </span>
                <span className="flex-1" style={{ color: t.mute }}>
                  {p.who} · {p.state}
                </span>
                <Key t={t} k="r">review</Key>
              </div>
            ))}
          </div>

          <div className="mt-8">
            <Head t={t} n={1}>
              Needs a rebase
            </Head>
            <div className="flex items-center py-3" style={{ borderBottom: `1px solid ${t.rule}` }}>
              <span className="w-14" style={{ color: t.accent }}>
                !
              </span>
              <span className="w-[230px] truncate">feat/checkout-redesign</span>
              <span className="w-28" style={{ color: t.mute }}>
                web-app
              </span>
              <span className="flex-1" style={{ color: t.mute }}>
                6 commits behind main
              </span>
              <Key t={t} k="b">rebase</Key>
            </div>
          </div>
        </main>

        <aside className="w-[360px] shrink-0 px-7 pt-10" style={{ borderLeft: `1px solid ${t.ink}` }}>
          <div style={{ color: t.mute }}>#487 · web-app · feat/checkout-redesign</div>
          <h2 className="mt-2 font-serif text-[26px] leading-tight">Checkout redesign</h2>
          <p className="mt-4 font-serif text-[16px] leading-[1.55] text-[#3d3a34]">
            Your branch and last night's <em>cart totals</em> change both rewrote the order summary. Two files conflict. The
            rest of your work is untouched and checks passed before the drift.
          </p>

          <div className="mt-6">
            <Head t={t} n={2} soft>
              Conflicts
            </Head>
            {[
              ['OrderSummary.tsx', 'both sides changed the totals row'],
              ['checkout.css', 'spacing tokens renamed on main'],
            ].map(([f, why]) => (
              <div key={f} className="py-2.5" style={{ borderBottom: `1px solid ${t.rule}` }}>
                <div>{f}</div>
                <div className="mt-0.5 font-sans text-[12.5px]" style={{ color: t.mute }}>
                  {why}
                </div>
              </div>
            ))}
          </div>

          <div className="mt-6 space-y-2">
            <div className="flex items-center justify-between px-3 py-2.5 text-[#faf8f2]" style={{ background: t.ink }}>
              <span>fix with Claude</span>
              <span className="opacity-60">[f]</span>
            </div>
            <div className="flex items-center justify-between px-3 py-2.5" style={{ border: `1px solid ${t.rule}` }}>
              <span>open the diff</span>
              <span style={{ color: t.mute }}>[d]</span>
            </div>
          </div>
        </aside>
      </div>

      <CommandBar t={t} text="fix the conflict on #487 and tell me what you changed" hint="↑↓ move · ⏎ open · ⌘K anything · ? keys" />
    </div>
  )
}
