import type { ReactNode } from 'react'
import { GitBranch, Sparkles } from 'lucide-react'
import { App5, BranchButton, BranchMenu, BrowserPane, Caret, Claude, Composer, Me, Palette, RepoList, Step } from './parts'

function K({ children }: { children: ReactNode }) {
  return <span className="rounded bg-(--sel) px-1 py-px font-mono text-[0.88em]">{children}</span>
}

function ChatColumn({ children, composer }: { children: ReactNode; composer: ReactNode }) {
  return (
    <>
      <div className="min-h-0 flex-1 overflow-hidden px-8 pt-6">
        <div className="mx-auto max-w-[540px] space-y-4">{children}</div>
      </div>
      <div className="px-8 pb-4 pt-2">
        <div className="mx-auto max-w-[540px]">{composer}</div>
      </div>
    </>
  )
}

function SettledChat() {
  return (
    <ChatColumn composer={<Composer />}>
      <Me>The totals on checkout look wrong after the rebase. Can you show me?</Me>
      <Claude>
        I started the dev server and opened checkout on the right. The total rendered twice: once from main's new rows and once
        from your <K>TotalsRow</K>.
      </Claude>
      <Claude>I removed the duplicate. Have a look; nothing is committed.</Claude>
      <div className="rounded-lg border border-(--border) px-3 py-1.5">
        <Step time="4s">Started npm run dev</Step>
        <Step time="2s">Read OrderSummary.tsx</Step>
        <Step time="6s">Edited 1 file · +2 −5</Step>
      </div>
    </ChatColumn>
  )
}

/** Q — Workspace with the branch dropdown open: yours on top, colleagues' below, read-only. */
export function BranchPicker() {
  return (
    <App5
      sidebar={<RepoList active="web-app" />}
      bar={<BranchButton repo="web-app" branch="feat/checkout-redesign" open />}
      right={<BrowserPane />}
      status={['web-app · feat/checkout-redesign', '1 file changed · not committed']}
    >
      <BranchMenu />
      <SettledChat />
    </App5>
  )
}

/** R — Live chat: steps tick in, the answer streams, the browser reloads beside it. */
export function LiveChat() {
  return (
    <App5
      sidebar={<RepoList active="web-app" />}
      bar={<BranchButton repo="web-app" branch="feat/checkout-redesign" note="6 behind main" />}
      right={<BrowserPane fresh />}
      status={['web-app · feat/checkout-redesign', 'Claude is working · 14s']}
    >
      <ChatColumn composer={<Composer placeholder="Add to this while it runs…" live />}>
        <Me>The totals on checkout look wrong after the rebase. Can you show me?</Me>
        <Claude>
          I started the dev server and opened checkout on the right. The total rendered twice: once from main's new rows and
          once from your <K>TotalsRow</K>.
        </Claude>
        <Me>Keep main's rows, drop mine. Make Total bold.</Me>
        <div className="rounded-lg border border-(--border) px-3 py-1.5">
          <Step time="2s">Read OrderSummary.tsx</Step>
          <Step time="5s">Edited 2 files · +4 −6</Step>
          <Step time="1s">Page reloaded</Step>
          <Step live time="6s">
            Running 14 checkout tests
          </Step>
        </div>
        <Claude>
          Done on screen: main's three rows stay, yours is gone, and Total is bold. I'm running the checkout tests now and will
          <Caret />
        </Claude>
      </ChatColumn>
    </App5>
  )
}

const prs: [n: number, title: string, repo: string, who: string, state: string, tone: string, sum: string, flag?: string][] = [
  [487, 'Checkout redesign', 'web-app', 'you', 'Conflict', 'bad', 'New order summary and pay button. Conflicts with last night\'s cart totals change in two files; everything else is clean.', 'Needs you'],
  [482, 'Sliding-window rate limiter', 'api-gateway', 'Mira', 'Review requested', 'wait', 'Replaces the fixed-window limiter. Adds one Redis call per request and changes the 429 response body.', 'Touches auth middleware you own'],
  [491, 'Webhooks v2 handlers', 'billing-core', 'you', 'Ready to merge', 'ok', 'Rewrites four webhook handlers for the v2 payload. Old handlers stay behind a flag. Tests pass, one approval.'],
  [479, 'Dark colour tokens', 'design-system', 'Jonas', 'Review requested', 'wait', 'Renames 38 colour tokens and adds dark values. No visual change in light mode.', 'Overlaps your chore/tokens'],
  [476, 'Trim gateway cold start', 'api-gateway', 'you', 'Checks running', 'wait', 'Lazy-loads the route table. Cold start drops from about 900 ms to 300 ms in the benchmark.'],
]
const tone: Record<string, string> = { ok: 'text-(--add)', bad: 'text-(--accent)', wait: 'text-(--mute)' }

/** S — Pull requests across every repo, each one summarised. */
export function PullRequests() {
  return (
    <App5
      sidebar={<RepoList active="all" />}
      bar={
        <>
          <span className="font-medium">Pull requests</span>
          <span className="text-(--faint)">across 11 repos</span>
          <div className="ml-auto flex gap-1 text-[11.5px]">
            {['All 5', 'Yours 3', 'To review 2'].map((f, i) => (
              <span key={f} className={`rounded px-2 py-1 ${i === 0 ? 'bg-(--sel)' : 'text-(--mute)'}`}>
                {f}
              </span>
            ))}
          </div>
        </>
      }
      status={['all repos', 'summaries updated 2 min ago']}
    >
      <div className="min-h-0 flex-1 overflow-hidden px-10 pt-5">
        <div className="mb-4 flex items-start gap-3 rounded-lg border border-(--border) bg-(--side) px-4 py-3">
          <Sparkles size={14} className="mt-0.5 shrink-0 text-(--accent)" />
          <p className="text-[13px] leading-relaxed">
            One of yours is blocked by a conflict and one is ready to merge. Mira's limiter is the review to do first: it changes
            code you own and has waited a day.
          </p>
        </div>
        {prs.map(([n, title, repo, who, state, t, sum, flag]) => (
          <div key={n} className="flex gap-4 border-t border-(--border) py-3">
            <span className="w-10 shrink-0 pt-0.5 font-mono text-[11px] text-(--faint)">#{n}</span>
            <div className="min-w-0 flex-1">
              <div className="flex items-baseline gap-2.5">
                <span className="text-[13.5px] font-medium">{title}</span>
                <span className="font-mono text-[11px] text-(--faint)">{repo}</span>
                <span className="text-[11.5px] text-(--mute)">{who}</span>
                {flag && <span className="rounded bg-(--delbg) px-1.5 py-px text-[10.5px] text-(--accent)">{flag}</span>}
              </div>
              <p className="mt-1 max-w-[720px] text-[12.5px] leading-relaxed text-(--mute)">{sum}</p>
            </div>
            <span className={`w-[120px] shrink-0 pt-0.5 text-right text-[11.5px] ${tone[t]}`}>{state}</span>
          </div>
        ))}
      </div>
    </App5>
  )
}

/** T — A colleague's branch: summarised, readable, and locked. You can ask, not edit. */
export function ColleagueBranch() {
  return (
    <App5
      sidebar={<RepoList active="web-app" />}
      bar={<BranchButton repo="web-app" branch="feat/dark-tokens" readOnly note="Jonas · 7 commits · updated 5h ago" />}
      right={<BrowserPane />}
      status={['web-app · feat/dark-tokens (Jonas)', 'read-only · nothing here can change this branch']}
    >
      <ChatColumn composer={<Composer placeholder="Ask about this branch…" />}>
        <div className="rounded-lg border border-(--border) bg-(--side) p-4">
          <div className="flex items-center gap-2 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-(--mute)">
            <Sparkles size={11} className="text-(--accent)" /> What this branch does
          </div>
          <p className="mt-2 text-[13px] leading-[1.65]">
            Renames 38 colour tokens to the new scheme and adds dark values. Light mode should look identical. It is about two
            thirds done; the checkout page has not been converted yet.
          </p>
          <div className="mt-3 border-t border-(--border) pt-3 text-[12.5px] leading-relaxed">
            <span className="text-(--accent)">For you:</span> it renames <K>--space-row</K>, which your checkout redesign uses in
            4 places. Whoever merges second will have a conflict.
          </div>
          <div className="mt-3 flex gap-2 text-[12px]">
            <button className="flex items-center gap-1.5 rounded border border-(--border) px-2.5 py-1">
              <GitBranch size={11} /> Branch from here
            </button>
            <button className="rounded border border-(--border) px-2.5 py-1">See 23 changed files</button>
          </div>
        </div>
        <Me>Does his dark mode work on checkout yet?</Me>
        <Claude>
          Not yet. I ran his branch on the right: checkout still uses the old light values, so it stays white in dark mode. The
          header and cart are converted.
        </Claude>
      </ChatColumn>
    </App5>
  )
}

/** U — ⌘K: the only search. Repos, branches, PRs and a question to Claude from one box. */
export function CommandK() {
  return (
    <App5
      sidebar={<RepoList active="web-app" />}
      bar={<BranchButton repo="web-app" branch="feat/checkout-redesign" />}
      right={<BrowserPane />}
      status={['web-app · feat/checkout-redesign', '1 file changed · not committed']}
    >
      <SettledChat />
      <Palette />
    </App5>
  )
}
