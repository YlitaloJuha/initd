import { myPrs, reviewPrs } from '../data'
import { Diff, Shell, SideHead, Tabs, chalk, type DiffLine, type Theme } from './ide'

const conflict: DiffLine[] = [
  [' ', 'export function OrderSummary({ cart }: Props) {'],
  [' ', '  const totals = useTotals(cart)'],
  [' ', '  return ('],
  [' ', '    <section className="summary">'],
  ['@', '──── yours · feat/checkout-redesign'],
  ['+', '      <TotalsRow label="Total" value={totals.gross} emphasis />'],
  ['+', '      <PayButton cart={cart} />'],
  ['@', '──── main · cart totals (#471, Aiko)'],
  ['-', '      <Row label="Subtotal" value={totals.net} />'],
  ['-', '      <Row label="Tax" value={totals.tax} />'],
  ['-', '      <Row label="Total" value={totals.gross} />'],
  ['@', '────'],
  [' ', '    </section>'],
  [' ', '  )'],
  [' ', '}'],
]

const tone: Record<string, string> = { ok: 'text-(--add)', bad: 'text-(--accent)', wait: 'text-(--mute)' }

function PrRow({ n, title, meta, state, t, active }: { n: number; title: string; meta: string; state: string; t: string; active?: boolean }) {
  return (
    <div className={`mx-2 rounded px-2 py-1.5 ${active ? 'bg-(--sel)' : ''}`}>
      <div className="flex items-baseline gap-2">
        <span className="font-mono text-[10.5px] text-(--faint)">#{n}</span>
        <span className="truncate font-medium">{title}</span>
      </div>
      <div className="flex justify-between pl-[34px] text-[11px]">
        <span className="text-(--faint)">{meta}</span>
        <span className={tone[t]}>{state}</span>
      </div>
    </div>
  )
}

/** K — Desk: the source-control view rebuilt around PRs across every repo. */
export default function PrDesk({ t = chalk, compact = false }: { t?: Theme; compact?: boolean }) {
  return (
    <Shell
      t={t}
      compact={compact}
      activity={2}
      status={['web-app · feat/checkout-redesign', '2 conflicts · 6 behind main · TypeScript']}
      sidebar={
        <>
          <SideHead extra={myPrs.length}>Yours</SideHead>
          {myPrs.map((p, i) => (
            <PrRow key={p.n} n={p.n} title={p.title} meta={p.repo} state={p.state} t={p.tone} active={i === 1} />
          ))}
          <div className="mt-2 border-t border-(--border)" />
          <SideHead extra={reviewPrs.length}>To review</SideHead>
          {reviewPrs.map((p) => (
            <PrRow key={p.n} n={p.n} title={p.title} meta={`${p.repo} · ${p.who}`} state={p.state} t={p.tone} />
          ))}
          <div className="mt-2 border-t border-(--border)" />
          <SideHead extra={1}>Needs a rebase</SideHead>
          <div className="mx-2 px-2 py-1.5">
            <div className="truncate font-mono text-[11.5px]">feat/checkout-redesign</div>
            <div className="text-[11px] text-(--faint)">web-app · 6 commits behind main</div>
          </div>
          <div className="mt-2 border-t border-(--border)" />
          <SideHead extra={2}>Merged while away</SideHead>
          {[
            ['#471', 'Cart totals', 'Aiko'],
            ['#468', 'Gateway retries', 'Mira'],
          ].map(([n, title, who]) => (
            <div key={n} className="mx-2 flex items-baseline gap-2 px-2 py-1 text-(--mute)">
              <span className="font-mono text-[10.5px] text-(--faint)">{n}</span>
              {title}
              <span className="ml-auto text-[11px] text-(--faint)">{who}</span>
            </div>
          ))}
        </>
      }
    >
      <Tabs tabs={['#487 Checkout redesign', 'OrderSummary.tsx']} active={0} />
      <div className="min-h-0 flex-1 overflow-hidden">
        <div className="border-b border-(--border) px-8 py-6">
          <div className="font-mono text-[11px] text-(--mute)">#487 · web-app · feat/checkout-redesign → main</div>
          <h1 className="mt-1.5 text-[22px] font-semibold tracking-[-0.01em]">Checkout redesign</h1>
          <p className="mt-2 max-w-[680px] text-[14px] leading-relaxed text-(--mute)">
            Your branch and last night's cart totals change both rewrote the order summary. Two files conflict; the rest of
            your work is untouched and checks passed before the drift.
          </p>
          <div className="mt-4 flex gap-2">
            <button className="rounded bg-(--ink) px-3 py-1.5 text-[12px] font-medium text-(--bg)">Let Claude resolve both</button>
            <button className="rounded border border-(--border) px-3 py-1.5 text-[12px]">Rebase only</button>
            <button className="rounded border border-(--border) px-3 py-1.5 text-[12px]">Open full diff</button>
          </div>
        </div>

        <div className="flex h-8 items-center border-b border-(--border) bg-(--side) px-4 font-mono text-[11.5px]">
          src/checkout/OrderSummary.tsx
          <span className="ml-3 font-sans text-[11px] text-(--accent)">conflict 1 of 2</span>
          <span className="ml-auto flex gap-4 font-sans text-[11.5px] text-(--mute)">
            <span>Keep yours</span>
            <span>Keep main</span>
            <span className="text-(--ink)">Keep both</span>
          </span>
        </div>
        <div className="pt-2">
          <Diff lines={conflict} start={18} />
        </div>
        <p className="mx-8 mt-4 max-w-[640px] border-l-2 border-(--accent) pl-3 text-[12.5px] leading-relaxed text-(--mute)">
          Suggested: keep main's three rows, then your pay button. Your <span className="font-mono text-[11.5px]">TotalsRow</span>{' '}
          duplicates the Total row that main already renders.
        </p>
      </div>
    </Shell>
  )
}
