import { BookOpen, GitPullRequest, House } from 'lucide-react'
import { Lights } from '../Frame'
import { areas, implications, sessions, teammates, wiki } from '../data'

const dot = { working: 'bg-[#b5562b]', waiting: 'bg-[#2b2620]', done: 'bg-transparent', idle: 'bg-transparent' }

/** A — Morning Paper: the catch-up is the home screen, set like a short letter. */
export default function Paper() {
  return (
    <div className="flex h-full w-full flex-col bg-[#f5f1e8] font-sans text-[13px] text-[#2b2620]">
      <div className="flex h-11 shrink-0 items-center border-b border-[#e2dccf] px-4">
        <Lights />
        <div className="flex-1 text-center font-serif text-[15px] italic text-[#8a8173]">initd</div>
        <div className="flex items-center gap-2 text-[12px] text-[#8a8173]">
          <span className="size-1.5 rounded-full bg-[#b5562b]" />3 agents working
        </div>
      </div>

      <div className="flex min-h-0 flex-1">
        <aside className="flex w-[228px] shrink-0 flex-col border-r border-[#e2dccf] px-3 py-5">
          <nav className="space-y-0.5">
            <div className="flex items-center gap-2.5 rounded-md bg-[#eae4d6] px-2.5 py-1.5 font-medium">
              <House size={14} /> Home
            </div>
            <div className="flex items-center gap-2.5 px-2.5 py-1.5 text-[#5c5548]">
              <GitPullRequest size={14} /> main
              <span className="ml-auto text-[11px] text-[#8a8173]">5 PRs</span>
            </div>
            <div className="flex items-center gap-2.5 px-2.5 py-1.5 text-[#5c5548]">
              <BookOpen size={14} /> Wiki
              <span className="ml-auto text-[11px] text-[#b5562b]">3 to review</span>
            </div>
          </nav>

          {areas.map((a) => (
            <div key={a.name} className="mt-6">
              <div className="px-2.5 pb-1.5 text-[10.5px] font-medium uppercase tracking-[0.12em] text-[#a39a8a]">{a.name}</div>
              {a.repos.map((r) => (
                <div key={r.name} className="flex items-center px-2.5 py-1.5 text-[#5c5548]">
                  {r.name}
                  <span className={`ml-auto size-1.5 rounded-full ${dot[r.status]}`} />
                </div>
              ))}
            </div>
          ))}

          <div className="mt-auto px-2.5 text-[11px] leading-relaxed text-[#a39a8a]">
            <span className="mr-1.5 inline-block size-1.5 rounded-full bg-[#b5562b]" />working
            <span className="ml-3 mr-1.5 inline-block size-1.5 rounded-full bg-[#2b2620]" />needs you
          </div>
        </aside>

        <main className="min-w-0 flex-1 overflow-hidden px-16 pt-14">
          <div className="max-w-[600px]">
            <div className="text-[11px] font-medium uppercase tracking-[0.14em] text-[#a39a8a]">Monday 23 November · away 14 hours</div>
            <h1 className="mt-3 font-serif text-[40px] leading-[1.1] tracking-[-0.01em]">Three things need you this morning.</h1>
            <p className="mt-5 font-serif text-[18.5px] leading-[1.6] text-[#4a4338]">
              Six commits landed on <em>web-app</em> main overnight, so your checkout branch has drifted. The webhooks session
              finished three of four handlers on its own and is still going. The auth fix stopped at a question only you can
              answer.
            </p>

            <div className="mt-8 border-t border-[#d9d2c2]">
              {implications.map((i, n) => (
                <div key={i.text} className="flex items-center gap-5 border-b border-[#d9d2c2] py-4">
                  <span className="w-4 font-serif text-[20px] italic text-[#b5562b]">{n + 1}</span>
                  <div className="min-w-0 flex-1">
                    <div className="text-[14.5px] font-medium">{i.text}</div>
                    <div className="mt-0.5 text-[12.5px] text-[#8a8173]">{i.detail}</div>
                  </div>
                  <button
                    className={`rounded-full px-4 py-1.5 text-[12.5px] font-medium ${
                      n === 0 ? 'bg-[#2b2620] text-[#f5f1e8]' : 'border border-[#cfc7b5] text-[#2b2620]'
                    }`}
                  >
                    {i.action}
                  </button>
                </div>
              ))}
            </div>

            <div className="mt-9 text-[11px] font-medium uppercase tracking-[0.14em] text-[#a39a8a]">Still working, nothing to do</div>
            <div className="mt-3 space-y-3">
              {sessions
                .filter((s) => s.status === 'working')
                .map((s) => (
                  <div key={s.title} className="flex items-baseline gap-3">
                    <span className="size-1.5 shrink-0 -translate-y-0.5 rounded-full bg-[#b5562b]" />
                    <span className="font-medium">{s.title}</span>
                    <span className="truncate text-[#8a8173]">{s.summary}</span>
                  </div>
                ))}
            </div>
          </div>
        </main>

        <aside className="w-[300px] shrink-0 border-l border-[#e2dccf] px-6 pt-14">
          <div className="text-[11px] font-medium uppercase tracking-[0.14em] text-[#a39a8a]">Teammates</div>
          <div className="mt-4 space-y-5">
            {teammates.map((t) => (
              <div key={t.who}>
                <div className="flex items-baseline justify-between">
                  <span className="font-medium">{t.who}</span>
                  <span className="font-mono text-[10.5px] text-[#a39a8a]">{t.branch}</span>
                </div>
                <p className="mt-1 font-serif text-[14.5px] leading-snug text-[#4a4338]">{t.line}</p>
              </div>
            ))}
          </div>

          <div className="mt-10 text-[11px] font-medium uppercase tracking-[0.14em] text-[#a39a8a]">Home</div>
          <div className="mt-3">
            {wiki.map((w) => (
              <div key={w.name} className="flex justify-between py-1.5 text-[#5c5548]">
                {w.name}
                <span className={w.review ? 'text-[#b5562b]' : 'text-[#a39a8a]'}>{w.review ? `${w.count} to review` : w.count}</span>
              </div>
            ))}
          </div>
        </aside>
      </div>
    </div>
  )
}
