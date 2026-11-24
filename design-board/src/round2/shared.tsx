import type { ReactNode } from 'react'

export const tabs = ['home', 'main', 'sessions', 'team', 'wiki']

export type Tone = {
  ink: string // primary text + hard rules
  mute: string // secondary text
  faint: string // tertiary text
  rule: string // soft rules
  accent: string
}

export function TopBar({ active, t, right = '3 working · 1 waiting' }: { active: string; t: Tone; right?: string }) {
  return (
    <div className="flex h-11 shrink-0 items-center px-6 font-mono text-[12px]" style={{ borderBottom: `1px solid ${t.ink}` }}>
      <span className="font-serif text-[17px] italic">initd</span>
      <div className="ml-10 flex gap-6">
        {tabs.map((name, i) => (
          <span
            key={name}
            className={name === active ? 'font-semibold underline decoration-2 underline-offset-[14px]' : ''}
            style={name === active ? { textDecorationColor: t.accent } : { color: t.mute }}
          >
            <span className="mr-1.5 text-[10.5px]" style={{ color: t.faint }}>
              {i + 1}
            </span>
            {name}
          </span>
        ))}
      </div>
      <span className="ml-auto" style={{ color: t.mute }}>
        {right}
      </span>
    </div>
  )
}

export function CommandBar({ t, text, hint }: { t: Tone; text: string; hint: string }) {
  return (
    <div className="flex h-12 shrink-0 items-center px-6 font-mono text-[12.5px]" style={{ borderTop: `1px solid ${t.ink}` }}>
      <span style={{ color: t.accent }}>›</span>
      <span className="ml-3">{text}</span>
      <span className="ml-0.5 inline-block h-4 w-[7px]" style={{ background: t.ink }} />
      <span className="ml-auto" style={{ color: t.mute }}>
        {hint}
      </span>
    </div>
  )
}

export function Head({ t, children, n, soft = false }: { t: Tone; children: ReactNode; n?: number | string; soft?: boolean }) {
  return (
    <div className="flex items-baseline gap-3 pb-2 font-mono" style={{ borderBottom: `1px solid ${soft ? t.rule : t.ink}` }}>
      <span className="text-[11px] font-semibold uppercase tracking-[0.16em]">{children}</span>
      {n !== undefined && (
        <span className="text-[11px]" style={{ color: t.mute }}>
          {n}
        </span>
      )}
    </div>
  )
}

export function Key({ t, k, children }: { t: Tone; k: string; children: ReactNode }) {
  return (
    <span className="shrink-0 font-mono text-[12px]" style={{ color: t.mute }}>
      <span style={{ color: t.ink }}>[{k}]</span> {children}
    </span>
  )
}
