import { useEffect, useRef, useState, type ReactNode } from 'react'

export const W = 1280
export const H = 800

/** Renders a fixed 1280×800 app window and scales it to the available width. */
export function Frame({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null)
  const [scale, setScale] = useState(1)

  useEffect(() => {
    const el = ref.current
    if (!el) return
    const ro = new ResizeObserver(([e]) => setScale(e.contentRect.width / W))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  return (
    <div
      ref={ref}
      className="w-full overflow-hidden rounded-xl shadow-[0_30px_80px_-30px_rgba(0,0,0,0.45)] ring-1 ring-black/10"
      style={{ height: H * scale }}
    >
      <div style={{ width: W, height: H, transform: `scale(${scale})`, transformOrigin: 'top left' }}>{children}</div>
    </div>
  )
}

export function Lights({ muted = false }: { muted?: boolean }) {
  const c = muted ? ['bg-current/20', 'bg-current/20', 'bg-current/20'] : ['bg-[#ec6a5e]', 'bg-[#f4bf4f]', 'bg-[#61c554]']
  return (
    <div className="flex gap-2">
      {c.map((k, i) => (
        <span key={i} className={`size-3 rounded-full ${k}`} />
      ))}
    </div>
  )
}
