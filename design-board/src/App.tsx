import { useLayoutEffect, useSyncExternalStore, type ComponentType } from 'react'
import { Frame } from './Frame'
import Paper from './variants/Paper'
import Desk from './variants/Desk'
import Ledger from './variants/Ledger'
import Bento from './variants/Bento'
import Broadsheet from './round2/Broadsheet'
import Register from './round2/Register'
import Marginalia from './round2/Marginalia'
import Evening from './round2/Evening'
import HomeTab from './round3/HomeTab'
import CodeAgent from './round3/CodeAgent'
import PrDesk from './round3/PrDesk'
import SessionPinned from './round3/SessionPinned'
import { BranchPicker, ColleagueBranch, CommandK, LiveChat, PullRequests } from './round5/Screens'
import { RunFromTree, RunWithParams } from './round6/Run'
import { CatchUpDoc, FileAndSession, PrDeskDark, SessionAsFile } from './round4/Screens'

type Sample = {
  id: string
  name: string
  screen: string
  idea: string
  bestIf: string
  tradeoff: string
  type: string
  swatches: string[]
  View: ComponentType
}

const round1: Sample[] = [
  {
    id: 'A',
    name: 'Morning Paper',
    screen: 'Home · the catch-up',
    idea: 'Opens like a short letter. The summary is the screen; everything else sits in the margins.',
    bestIf: 'Calm matters most and the catch-up is the product.',
    tradeoff: 'Lowest density. Heavy users will want more on screen.',
    type: 'Newsreader + Inter',
    swatches: ['#f5f1e8', '#e2dccf', '#8a8173', '#2b2620', '#b5562b'],
    View: Paper,
  },
  {
    id: 'B',
    name: 'Night Desk',
    screen: 'A session · pinned context',
    idea: 'Three panes: the whole workspace as a tree, one session in focus, context pinned on the right.',
    bestIf: 'Most time is spent inside sessions, for hours at a stretch.',
    tradeoff: 'Closest to a familiar IDE, so the least distinctive.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#131519', '#23272e', '#7d8590', '#f2f3f5', '#e0a84e'],
    View: Desk,
  },
  {
    id: 'C',
    name: 'Ledger',
    screen: 'main · the PR desk',
    idea: 'Rules and rows, no cards. Every line has a key, and a command bar reaches everything.',
    bestIf: 'Users live on the keyboard and want status at a glance.',
    tradeoff: 'Austere. Less welcoming on first open.',
    type: 'JetBrains Mono + Inter',
    swatches: ['#fbfaf7', '#e6e3db', '#8c8a84', '#1a1a1a', '#d9431e'],
    View: Ledger,
  },
  {
    id: 'D',
    name: 'Bento',
    screen: 'Home · workspace overview',
    idea: 'One tile per kind of information, so each thing has exactly one place and a colour of its own.',
    bestIf: 'A friendly overview across many repos is the main draw.',
    tradeoff: 'Colour carries a lot, so it is the least quiet of the four.',
    type: 'Manrope',
    swatches: ['#f1eff6', '#fdf0c4', '#e5defa', '#d8f0e1', '#6b4fe0'],
    View: Bento,
  },
]

const round2: Sample[] = [
  {
    id: 'E',
    name: 'Broadsheet',
    screen: 'Home · the catch-up',
    idea: 'Morning Paper leads. The letter stays on top; Ledger gives it ruled rows, a key on every line and a command bar.',
    bestIf: 'You want the warmth of A, with C\'s speed once you know the keys.',
    tradeoff: 'Serif, sans and mono all appear; needs discipline to stay tidy.',
    type: 'Newsreader + Inter + JetBrains Mono',
    swatches: ['#f5f1e8', '#ddd6c6', '#8a8173', '#2b2620', '#b5562b'],
    View: Broadsheet,
  },
  {
    id: 'F',
    name: 'Register',
    screen: 'main · the PR desk',
    idea: 'Ledger leads. Same rows and keys, but every list opens with a written sentence and the selection is explained in prose.',
    bestIf: 'You want C\'s density, with summaries always ahead of detail.',
    tradeoff: 'Cooler and more tool-like than E.',
    type: 'JetBrains Mono + Newsreader',
    swatches: ['#faf8f2', '#e3dfd4', '#85827a', '#1a1a1a', '#d9431e'],
    View: Register,
  },
  {
    id: 'G',
    name: 'Marginalia',
    screen: 'A session · pinned context',
    idea: 'The screen neither A nor C showed. The session reads as a page; the index and the pinned context sit in its margins.',
    bestIf: 'You want to see how the blend holds up inside a long session.',
    tradeoff: 'A narrow reading column leaves less room for code and diffs.',
    type: 'Newsreader + JetBrains Mono',
    swatches: ['#f5f1e8', '#ebe5d6', '#8a8173', '#2b2620', '#b5562b'],
    View: Marginalia,
  },
  {
    id: 'H',
    name: 'Evening Edition',
    screen: 'Home · three columns',
    idea: 'The blend in dark ink, set as newspaper columns: what needs you, what is working, what others are doing.',
    bestIf: 'A dark theme is required, or you want everything on one screen.',
    tradeoff: 'Densest of the four; the catch-up gets less room to breathe.',
    type: 'Newsreader + Inter + JetBrains Mono',
    swatches: ['#171512', '#2e2a24', '#958d7d', '#ece5d6', '#e58a5a'],
    View: Evening,
  },
]

const round3: Sample[] = [
  {
    id: 'I',
    name: 'Workbench',
    screen: 'Home · catch-up as a tab',
    idea: 'A plain IDE frame. The explorer lists the whole workspace, the catch-up is just the first tab, and the bottom panel shows agents instead of logs.',
    bestIf: 'You want it to feel like an editor from the first second, with the paper tone kept.',
    tradeoff: 'The catch-up is one tab among many, so it is easier to ignore.',
    type: 'Inter + Newsreader + JetBrains Mono',
    swatches: ['#f8f5ee', '#f1ede3', '#dbd4c4', '#2b2620', '#b5562b'],
    View: HomeTab,
  },
  {
    id: 'J',
    name: 'Split',
    screen: 'Code + session side by side',
    idea: 'Closest to Cursor. Code and proposed changes in the editor, the session docked on the right with pinned context fixed above it.',
    bestIf: 'You read and edit code yourself while Claude works.',
    tradeoff: 'The most familiar of the four, and the least calm.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1c1d20', '#17181a', '#2a2c30', '#d9dbdf', '#e0a84e'],
    View: CodeAgent,
  },
  {
    id: 'K',
    name: 'Desk',
    screen: 'main · PR desk',
    idea: 'The source-control view rebuilt around PRs across every repo. Each PR opens with a written summary, then the conflict, then a suggestion.',
    bestIf: 'Reviewing, merging and fixing conflicts is the daily job.',
    tradeoff: 'Plain white and cool; the least character.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#ffffff', '#f6f6f4', '#e0dfda', '#1a1a1a', '#d9431e'],
    View: PrDesk,
  },
  {
    id: 'L',
    name: 'Reader',
    screen: 'A session · pinned column',
    idea: 'The same frame with the editor swapped for a readable session. Summary first, steps folded, pinned context in its own column.',
    bestIf: 'You mostly direct Claude and rarely type code yourself.',
    tradeoff: 'No code on screen until you open a diff.',
    type: 'Newsreader + Inter + JetBrains Mono',
    swatches: ['#1a1815', '#151310', '#2c2822', '#e9e2d3', '#e58a5a'],
    View: SessionPinned,
  },
]

const round4: Sample[] = [
  {
    id: 'M',
    name: 'File + session',
    screen: 'A file with a session beside it',
    idea: 'Your layout today: explorer, rendered markdown. The session docks on the right as a document, not a terminal. Your prompts are headings and Claude\'s steps fold away.',
    bestIf: 'You want to keep reading files while a session runs.',
    tradeoff: 'The session column is narrow for long answers.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: FileAndSession,
  },
  {
    id: 'N',
    name: 'Session as a file',
    screen: 'A session opened in the editor',
    idea: 'The session opens in a tab like any file. The sidebar holds an outline of its turns, so you jump instead of scroll, and a rail on the right marks where each turn sits.',
    bestIf: 'The terminal\'s endless scroll is the main thing to fix.',
    tradeoff: 'The file you were reading moves to another tab.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: SessionAsFile,
  },
  {
    id: 'O',
    name: 'Catch-up',
    screen: 'Home tab + agents panel',
    idea: 'The catch-up is a rendered document in the first tab. The explorer switches to repos and branches; the bottom panel lists agents where a terminal would be.',
    bestIf: 'You open the app to find out what changed.',
    tradeoff: 'Two explorers (files, workspace) to switch between.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: CatchUpDoc,
  },
  {
    id: 'P',
    name: 'PR desk',
    screen: 'main · PR desk',
    idea: 'Round 3\'s PR desk in the same look: PRs across every repo in the sidebar, a written summary, then the conflict.',
    bestIf: 'You want to check the look holds for diffs.',
    tradeoff: 'Unchanged in layout from round 3.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: PrDeskDark,
  },
]

const round5: Sample[] = [
  {
    id: 'Q',
    name: 'Branch dropdown',
    screen: 'Workspace · picker open',
    idea: "One dropdown per repo. Your branches on top with their state; colleagues' below with a lock and a one-line summary of what each does.",
    bestIf: "Check this for the branch list: order, labels, how much summary.",
    tradeoff: "Long branch lists will need grouping by person.",
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: BranchPicker,
  },
  {
    id: 'R',
    name: 'Live chat',
    screen: 'Chat while Claude works',
    idea: "Plain bubbles for you, plain text for Claude. Steps tick in as they finish, the answer streams, and the browser reloads beside it with the change outlined.",
    bestIf: "Check this for how alive the chat should feel.",
    tradeoff: "The mockup only pulses; real streaming needs a prototype to judge.",
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: LiveChat,
  },
  {
    id: 'S',
    name: 'Pull requests',
    screen: 'All repos · summarised',
    idea: "Every open PR you can see, across repos. One paragraph on top says what to do first; each PR gets two sentences and a flag if it touches your work.",
    bestIf: "Check this for summary length and the flags.",
    tradeoff: "Summaries cost a model call per PR update.",
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: PullRequests,
  },
  {
    id: 'T',
    name: 'Colleague branch',
    screen: 'Read-only view',
    idea: "Opening a colleague's branch shows what it does and what it means for you. You can ask about it and run it in the browser, but nothing can change it.",
    bestIf: "Check this for how read-only should feel.",
    tradeoff: "Running their branch locally needs a separate worktree.",
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: ColleagueBranch,
  },
  {
    id: 'U',
    name: 'Command K',
    screen: 'The only search',
    idea: "No search bars anywhere. One palette finds repos (cloned or not), branches, PRs, or sends the text to Claude.",
    bestIf: "Check this for what the palette should reach.",
    tradeoff: "Features are less discoverable without visible search.",
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: CommandK,
  },
]

const round6: Sample[] = [
  {
    id: 'V',
    name: 'Run from the tree',
    screen: 'Files · run icons',
    idea: 'Runnable files get a play icon. Files that take parameters get a second, sliders icon. A running file shows its port and a stop button. Output lands as cards, not a terminal.',
    bestIf: 'Check this for which files count as runnable and how output reads.',
    tradeoff: 'Icons on every runnable row add some noise to the tree.',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: RunFromTree,
  },
  {
    id: 'W',
    name: 'Run with parameters',
    screen: 'Files · parameter form',
    idea: "The script's own arguments become a form: text for required values, dates, chips for choices, switches for flags. Defaults are greyed, presets sit on top, and the command builds underneath.",
    bestIf: 'Check this for how the fields map to your real scripts.',
    tradeoff: 'Only works where arguments can be read (argparse, click, typer, package.json, Makefile).',
    type: 'Inter + JetBrains Mono',
    swatches: ['#1f1f1f', '#181818', '#2b2b2b', '#cccccc', '#d97757'],
    View: RunWithParams,
  },
]

const rounds = [
  {
    label: 'Round 6',
    title: 'Run things from the file tree',
    intro:
      'Two screens in the same app. The sidebar switches between Repos and Files; in Files, anything runnable can be started from its row.',
    samples: round6,
  },
  {
    label: 'Round 5',
    title: 'Repos, branches, PRs, a browser and a chat',
    intro:
      'One app in the round 4 look, built from the five things you listed. Left: every repo you can access. Top: the branch dropdown. Middle: the chat. Right: a browser for whatever Claude is serving on localhost.',
    samples: round5,
  },
  {
    label: 'Round 4',
    title: 'Your editor, with sessions you can read',
    intro:
      'One look, matched to your VSCodium setup: neutral dark, files first, rendered markdown. The activity bar is gone; four small icons sit above the explorer. Sessions are documents with headings, folds and an outline.',
    samples: round4,
  },
  {
    label: 'Round 3',
    title: 'The IDE frame, minus the clutter',
    intro:
      'Title bar with one search box, six fixed views in the activity bar, explorer, tabs, one bottom panel, status bar. No extension icons, no badges, no toolbars. The explorer shows areas, repos and branches instead of files.',
    samples: round3,
  },
  {
    label: 'Round 2',
    title: 'Ledger meets Morning Paper',
    intro:
      'Four blends of the two you picked. Shared rules: serif for anything Claude wrote, mono for anything git wrote, hairlines instead of cards, one accent, a key on every action.',
    samples: round2,
  },
  {
    label: 'Round 1',
    title: 'What could initd look like?',
    intro:
      'Four directions for the same product, each shown on the screen it handles best. All four use the same workspace data, so differences are down to layout, type and tone.',
    samples: round1,
  },
]

function listenToHash(change: () => void) {
  window.addEventListener('hashchange', change)
  return () => window.removeEventListener('hashchange', change)
}

function roundId(label: string) {
  return label.toLowerCase().replace(' ', '-')
}

function currentRound() {
  const id = window.location.hash.slice(1)
  return rounds.find(round => roundId(round.label) === id || round.samples.some(s => s.id === id)) ?? rounds[0]
}

export default function App() {
  const round = useSyncExternalStore(listenToHash, currentRound)
  const { samples, title, intro } = round
  // An anchor in a different round only exists after React has mounted it.
  useLayoutEffect(() => {
    document.getElementById(window.location.hash.slice(1))?.scrollIntoView({ behavior: 'instant' })
  }, [round])
  return (
    <div className="min-h-screen bg-[#e7e5e0] font-sans text-[#1c1b19]">
      <header className="sticky top-0 z-10 border-b border-black/10 bg-[#e7e5e0]/90 backdrop-blur">
        <div className="mx-auto flex max-w-[1360px] flex-wrap items-center gap-x-6 gap-y-2 px-4 py-3 sm:px-8">
          <span className="font-mono text-[14px] font-semibold">initd</span>
          <div className="flex min-w-0 overflow-x-auto rounded-full bg-black/5 p-0.5 whitespace-nowrap">
            {rounds.map(x => (
              <a
                key={x.label}
                href={`#${roundId(x.label)}`}
                aria-current={x === round ? 'page' : undefined}
                className={`rounded-full px-3 py-1 text-[13px] ${x === round ? 'bg-white font-medium shadow-sm' : 'text-black/50'}`}
              >
                {x.label}
              </a>
            ))}
          </div>
          <nav className="flex min-w-0 gap-1 overflow-x-auto whitespace-nowrap xl:ml-auto">
            {samples.map((s) => (
              <a key={s.id} href={`#${s.id}`} className="rounded-full px-3 py-1 text-[13px] text-black/60 hover:bg-black/5 hover:text-black">
                <span className="mr-1.5 font-mono text-[11px] text-black/40">{s.id}</span>
                {s.name}
              </a>
            ))}
          </nav>
        </div>
      </header>

      <div id={roundId(round.label)} className="mx-auto max-w-[1360px] scroll-mt-32 px-4 pb-24 sm:px-8">
        <div className="max-w-[640px] py-14">
          <h1 className="text-[34px] font-semibold leading-tight tracking-[-0.02em]">{title}</h1>
          <p className="mt-3 text-[16px] leading-relaxed text-black/60">{intro}</p>
        </div>

        <div className="space-y-24">
          {samples.map(({ View, ...s }) => (
            <section key={s.id} id={s.id} className="scroll-mt-32">
              <div className="mb-6 grid grid-cols-1 gap-6 lg:grid-cols-[1.2fr_1fr_1fr_auto]">
                <div>
                  <div className="flex items-baseline gap-3">
                    <span className="font-mono text-[13px] text-black/40">{s.id}</span>
                    <h2 className="text-[24px] font-semibold tracking-[-0.01em]">{s.name}</h2>
                  </div>
                  <p className="mt-2 text-[14.5px] leading-relaxed text-black/70">{s.idea}</p>
                </div>
                <Note label="Choose it if">{s.bestIf}</Note>
                <Note label="Trade-off">{s.tradeoff}</Note>
                <div>
                  <div className="flex">
                    {s.swatches.map((c) => (
                      <span key={c} className="size-7 border border-black/10 first:rounded-l-md last:rounded-r-md" style={{ background: c }} />
                    ))}
                  </div>
                  <div className="mt-2 text-[12px] text-black/50">{s.type}</div>
                  <div className="text-[12px] text-black/50">Shown: {s.screen}</div>
                </div>
              </div>
              <Frame>
                <View />
              </Frame>
            </section>
          ))}
        </div>
      </div>
    </div>
  )
}

function Note({ label, children }: { label: string; children: string }) {
  return (
    <div>
      <div className="text-[11px] font-medium uppercase tracking-[0.12em] text-black/40">{label}</div>
      <p className="mt-2 text-[14px] leading-relaxed text-black/70">{children}</p>
    </div>
  )
}
