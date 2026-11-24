import { ArrowUpRight, GitPullRequest, House, Search, Sparkles } from 'lucide-react'
import { Lights } from '../Frame'
import { implications, myPrs, reviewPrs, sessions, teammates, wiki } from '../data'

function Ring({ value, waiting }: { value: number; waiting: boolean }) {
  const c = 2 * Math.PI * 15
  return (
    <svg width="38" height="38" viewBox="0 0 38 38" className="shrink-0 -rotate-90">
      <circle cx="19" cy="19" r="15" fill="none" stroke="#ebe8f4" strokeWidth="4" />
      <circle
        cx="19"
        cy="19"
        r="15"
        fill="none"
        stroke={waiting ? '#e8703a' : '#6b4fe0'}
        strokeWidth="4"
        strokeLinecap="round"
        strokeDasharray={`${c * value} ${c}`}
      />
    </svg>
  )
}

const pill: Record<string, string> = { ok: 'bg-[#d8f0e1] text-[#1f6b43]', bad: 'bg-[#fde0d2] text-[#a8431a]', wait: 'bg-[#ebe8f4] text-[#5d5878]' }
const avatar = ['bg-[#fde0d2]', 'bg-[#d8f0e1]', 'bg-[#e5defa]']

/** D — Bento: the whole workspace as soft tiles on one overview. */
export default function Bento() {
  return (
    <div className="flex h-full w-full flex-col bg-[#f1eff6] font-round text-[13px] text-[#26233a]">
      <div className="flex h-14 shrink-0 items-center gap-4 px-5">
        <Lights />
        <div className="ml-3 flex items-center gap-2 rounded-full bg-white px-3.5 py-1.5 font-semibold shadow-sm">
          <House size={14} className="text-[#6b4fe0]" /> home
        </div>
        {['Sessions', 'main', 'Team', 'Wiki'].map((t) => (
          <span key={t} className="font-medium text-[#77728f]">
            {t}
          </span>
        ))}
        <div className="ml-auto flex w-[260px] items-center gap-2 rounded-full bg-white/70 px-3.5 py-1.5 text-[#9a96b0]">
          <Search size={13} /> Search repos, branches, sessions
        </div>
      </div>

      <div className="grid min-h-0 flex-1 grid-cols-12 grid-rows-[1fr_1fr] gap-4 px-5 pb-5">
        <section className="col-span-7 flex flex-col rounded-[22px] bg-[#fdf0c4] p-7">
          <div className="flex items-center gap-2 text-[12px] font-semibold text-[#8a6d12]">
            <Sparkles size={14} /> While you were away · 14 hours
          </div>
          <h1 className="mt-3 max-w-[520px] text-[28px] font-bold leading-[1.15] tracking-[-0.02em]">
            Mostly quiet. One branch drifted, one session has a question.
          </h1>
          <div className="mt-auto space-y-2">
            {implications.map((i, n) => (
              <div key={i.text} className="flex items-center gap-3 rounded-2xl bg-white/70 px-4 py-2.5">
                <div className="min-w-0 flex-1">
                  <span className="font-semibold">{i.text}</span>
                  <span className="ml-2 text-[#8f8566]">{i.detail}</span>
                </div>
                <button className={`rounded-full px-3.5 py-1 text-[12px] font-semibold ${n === 0 ? 'bg-[#26233a] text-white' : 'bg-white text-[#26233a]'}`}>
                  {i.action}
                </button>
              </div>
            ))}
          </div>
        </section>

        <section className="col-span-5 flex flex-col rounded-[22px] bg-white p-6">
          <div className="flex items-baseline justify-between">
            <h2 className="text-[17px] font-bold tracking-[-0.01em]">3 agents working</h2>
            <span className="text-[12px] font-semibold text-[#e8703a]">1 waiting</span>
          </div>
          <div className="mt-3 flex flex-1 flex-col justify-between">
            {sessions.map((s) => (
              <div key={s.title} className="flex items-center gap-3">
                <Ring value={s.progress} waiting={s.status === 'waiting'} />
                <div className="min-w-0">
                  <div className="truncate font-semibold">{s.title}</div>
                  <div className="truncate text-[12px] text-[#77728f]">
                    {s.repo} · {s.summary}
                  </div>
                </div>
              </div>
            ))}
          </div>
        </section>

        <section className="col-span-5 flex flex-col rounded-[22px] bg-white p-6">
          <div className="flex items-center gap-2">
            <GitPullRequest size={16} className="text-[#6b4fe0]" />
            <h2 className="text-[17px] font-bold tracking-[-0.01em]">PR desk</h2>
            <ArrowUpRight size={15} className="ml-auto text-[#b3afc6]" />
          </div>
          <div className="mt-3 flex flex-1 flex-col justify-between">
            {[...myPrs, ...reviewPrs].map((p) => (
              <div key={p.n} className="flex items-center gap-3">
                <span className="w-9 text-[12px] text-[#9a96b0]">#{p.n}</span>
                <span className="min-w-0 flex-1 truncate font-semibold">{p.title}</span>
                {'who' in p ? <span className="text-[12px] text-[#77728f]">{String(p.who)}</span> : null}
                <span className={`rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${pill[p.tone]}`}>{p.state}</span>
              </div>
            ))}
          </div>
        </section>

        <section className="col-span-4 flex flex-col rounded-[22px] bg-[#e5defa] p-6">
          <h2 className="text-[17px] font-bold tracking-[-0.01em]">Teammates</h2>
          <div className="mt-3 flex flex-1 flex-col justify-between">
            {teammates.map((t, i) => (
              <div key={t.who} className="flex gap-3">
                <span className={`flex size-8 shrink-0 items-center justify-center rounded-full text-[12px] font-bold ${avatar[i]} ring-2 ring-white`}>
                  {t.who[0]}
                </span>
                <div className="min-w-0">
                  <div className="text-[11.5px] font-semibold text-[#5b4bb0]">{t.repo}</div>
                  <div className="text-[12.5px] leading-snug">{t.line}</div>
                </div>
              </div>
            ))}
          </div>
        </section>

        <section className="col-span-3 flex flex-col rounded-[22px] bg-[#d8f0e1] p-6">
          <h2 className="text-[17px] font-bold tracking-[-0.01em]">Home repo</h2>
          <div className="mt-3 flex flex-1 flex-col justify-between">
            {wiki.map((w) => (
              <div key={w.name} className="flex items-center justify-between">
                <span className="font-medium">{w.name}</span>
                {w.review ? (
                  <span className="rounded-full bg-[#26233a] px-2.5 py-0.5 text-[11px] font-semibold text-white">{w.count} to review</span>
                ) : (
                  <span className="text-[12px] text-[#4f8a68]">{w.count}</span>
                )}
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  )
}
