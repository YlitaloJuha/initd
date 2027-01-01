type Status = 'working' | 'waiting' | 'done' | 'idle'

type Area = { name: string; repos: { name: string; status: Status }[] }
type Session = {
  title: string
  repo: string
  branch: string
  status: Status
  summary: string
  progress: number
}

export const areas: Area[] = [
  {
    name: 'Platform',
    repos: [
      { name: 'api-gateway', status: 'waiting' },
      { name: 'billing-core', status: 'working' },
      { name: 'infra', status: 'idle' },
    ],
  },
  {
    name: 'Product',
    repos: [
      { name: 'web-app', status: 'working' },
      { name: 'mobile', status: 'idle' },
      { name: 'design-system', status: 'working' },
    ],
  },
]

export const sessions: Session[] = [
  {
    title: 'Migrate billing webhooks to v2',
    repo: 'billing-core',
    branch: 'feat/webhooks-v2',
    status: 'working',
    summary: 'Rewrote 3 of 4 handlers. Tests green so far.',
    progress: 0.75,
  },
  {
    title: 'Upgrade web-app to React 19',
    repo: 'web-app',
    branch: 'chore/react-19',
    status: 'working',
    summary: 'Replacing forwardRef in 41 components.',
    progress: 0.4,
  },
  {
    title: 'Sync colour tokens',
    repo: 'design-system',
    branch: 'chore/tokens',
    status: 'working',
    summary: 'Generating tokens from the Figma export.',
    progress: 0.2,
  },
  {
    title: 'Fix flaky auth test',
    repo: 'api-gateway',
    branch: 'fix/auth-flake',
    status: 'waiting',
    summary: 'Needs a decision: mock the clock, or retry?',
    progress: 0.9,
  },
]

export const implications = [
  { text: 'feat/checkout-redesign needs a rebase', detail: '6 commits landed on web-app main', action: 'Rebase' },
  { text: 'Fix flaky auth test is waiting for you', detail: 'One question, two options', action: 'Answer' },
  { text: 'Mira asked for your review', detail: '#482 Sliding-window rate limiter', action: 'Review' },
]

export const myPrs = [
  { n: 491, title: 'Webhooks v2 handlers', repo: 'billing-core', state: 'Ready to merge', tone: 'ok' },
  { n: 487, title: 'Checkout redesign', repo: 'web-app', state: 'Conflict with main', tone: 'bad' },
  { n: 476, title: 'Trim gateway cold start', repo: 'api-gateway', state: 'Checks running', tone: 'wait' },
]

export const reviewPrs = [
  { n: 482, title: 'Sliding-window rate limiter', repo: 'api-gateway', who: 'Mira', state: 'Waiting 1 day', tone: 'wait' },
  { n: 479, title: 'Dark colour tokens', repo: 'design-system', who: 'Jonas', state: 'New today', tone: 'ok' },
]

export const teammates = [
  { who: 'Mira', branch: 'feat/rate-limiter', repo: 'api-gateway', line: 'Adds a sliding-window limiter; touches the auth middleware you own.' },
  { who: 'Jonas', branch: 'feat/dark-tokens', repo: 'design-system', line: 'Renames colour tokens. Will overlap with your chore/tokens.' },
  { who: 'Aiko', branch: 'fix/ios-keyboard', repo: 'mobile', line: 'Stops the keyboard covering the pay button on checkout.' },
]

export const wiki = [
  { name: 'House rules', count: 12 },
  { name: 'Skills', count: 9 },
  { name: 'Coding standards', count: 24 },
  { name: 'Glossary', count: 61 },
  { name: 'Decisions', count: 17 },
  { name: 'Learned by Claude', count: 3, review: true },
]
