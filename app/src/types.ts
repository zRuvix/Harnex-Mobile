/** What the server says, as its Rust code writes it. */
export type Id = string
export type Mode = 'plan' | 'ask' | 'auto' | 'full'
export type Effort = 'auto' | 'low' | 'medium' | 'high' | 'max'
export type Mood = 'idle' | 'working' | 'asking' | 'failed' | 'limited'
export type Pick = { endpoint: Id; model: string }

export interface Chat {
  /** Without a project it is empty, and `agent` is empty for the one Harnex brings itself. */
  id: Id; project: Id; agent: string; options: Record<string, string>; model: string; resume_at: number | null; title: string; mood: Mood; pick: Pick; mode: Mode; effort: Effort
  made: number; at: number; since: number; now: string; plan: { text: string; state: 'open' | 'now' | 'done' }[]
  filled: number; fits: number; tokens: number; cost: number; helpers: number
  copy: string | null; fresh: boolean; archived: boolean; rev: number
}
export type State = 'running' | 'asking' | 'done' | 'failed' | 'denied' | 'stopped'
export interface FileChange { path: string; added: number; removed: number; lines: string[] }
export interface Asks { id: string; why: string; always?: string; grave: boolean }
export interface Tool {
  kind: 'tool'; name: string; title: string; state: State; ms: number; detail?: string; output?: string; cut?: boolean
  changes?: FileChange[]; images?: string[]; asks?: Asks; helper?: { kind: string; steps: number; now: string }; preview?: { port: number; path: string }
}
export type What =
  | { kind: 'user'; text: string; images?: string[]; files?: { name: string; path: string; size: number }[]; before?: string; waits: boolean }
  | { kind: 'text'; text: string }
  | { kind: 'thinking'; text: string; ms: number }
  | Tool
  | { kind: 'question'; ask: string; text: string; options: string[]; several: boolean; answer?: string }
  | { kind: 'note'; text: string; bad: boolean }
export type Item = { id: Id; rev: number; at: number; under?: Id } & What
export type Answer = { say: 'yes' } | { say: 'always' } | { say: 'no'; text: string } | { say: 'text'; text: string }

export interface Price { input: number; output: number; cached: number }
export interface Model { id: string; name?: string; context: number; output: number; vision: boolean; price?: Price }
export type Kind = 'openai' | 'responses' | 'anthropic'
export interface Endpoint { id: Id; name: string; kind: Kind; url: string; headers?: Record<string, string>; models: Model[] }
export interface McpServer { name: string; on: boolean; command: string; env: Record<string, string>; url: string; headers: Record<string, string> }
export interface McpState { name: string; on: boolean; state: 'ready' | 'starting' | 'failed' | 'off'; why: string; tools: string[] }
export interface Config {
  name: string; endpoints: Endpoint[]; pick: Pick; small: Pick | null; mode: Mode; effort: Effort; about: string
  search: 'none' | 'brave' | 'tavily' | 'exa' | 'searxng'; search_url: string; mcp: McpServer[]; most_tokens: number; projects: string
  agent: string; agents: Record<string, Hired>; shared: { rules: boolean; skills: boolean; mcp: boolean }
  alerts: { on: boolean; disk: number; memory: number; crashes: boolean; restart: boolean; services: string[] }; go_on: boolean; at_once: number
}

// The agents of others ----------------------------------------------------------------------

export type Way = 'account' | 'key' | 'endpoint'
export interface Hired { off: boolean; way: Way; endpoint: Pick; program: string; args: string; env: Record<string, string>; knobs: Record<string, string>; options: Record<string, string>; helpers: boolean }
export interface Opt { id: string; name: string; kind: 'model' | 'effort' | 'mode' | 'other'; value: string; choices: { value: string; name: string; about?: string }[] }
export interface Limit { name: string; used: number; resets: number | null; when: string; /** In credits or money. */ amount?: string; /** It has only that, and no share. */ loose?: boolean }
export type Knob = { id: string; name: string; about: string } & ({ as: 'switch' } | { as: 'text' } | { as: 'pick'; of: [string, string][] })
export interface Agent {
  id: string; name: string; icon: string; maker: string; docs: string; care: string; source: string
  state: 'missing' | 'off' | 'unknown' | 'ready' | 'sign_in' | 'broken'; why: string; version: string; newest: string | null; at: number
  account: { signed_in: boolean; who: string; plan: string } | null; options: Opt[]; ours: boolean; program: string | null; looking: boolean; plan: { at: number; limits: Limit[] | null } | null
  signs: boolean; login_note: string; logs_out: boolean; resumes: boolean; takes_key: boolean; key: boolean; key_page: string; endpoints: Id[]; takes_endpoint: boolean; takes: string[]
  knobs: Knob[]; hired: Hired; helpers: boolean
}

// Later -------------------------------------------------------------------------------------

/** A file that was sent for a message, by the name the phone gave it. */
export interface Given { id: Id; name: string; size: number }
export interface NewChat { project: Id; agent: string | null; options: Record<string, string>; title: string; text: string; images: { mime: string; data: string }[]; files?: Given[]; pick: Pick | null; mode: Mode | null; effort: Effort | null; copy: boolean }
export interface Job { id: Id; new: NewChat; state: 'waiting' | 'running' | 'done' | 'failed'; chat: Id; at: number }
export interface Queue { jobs: Job[]; paused: boolean }
export type Every = { how: 'once'; at: number } | { how: 'hours'; hours: number } | { how: 'days'; days: number[]; minute: number }
export interface Schedule { id: Id; name: string; on: boolean; new: NewChat; every: Every; same: boolean; zone: number; next: number; last: number; chat: Id; why: string }
export interface View { id: Id; chat: Id; url: string; title: string; loading: boolean; taken: boolean; live: boolean }
export interface Update { from: string; to: string; at: number; state: 'trying' | 'good' | 'back' }
export interface Project { id: Id; name: string; folder: string; made: number; about: string; check: string; allowed: string[]; no_internet: boolean }
export interface App { id: Id; name: string; command: string; folder: string; project: Id; chat: Id | null; pid: number; since: number; running: boolean; code: number | null }
export interface Term { id: Id; name: string; folder: string; made: number; ended: boolean; code: number | null; agent: string; what: string }
export interface About { host: string; system: string; kernel: string; arch: string; cpu: string; cores: number; user: string; addresses: string[] }
export interface Now { at: number; cpu: number; memory: number; down: number; up: number }
export interface Process { pid: number; name: string; command: string; user: string; cpu: number; memory: number }
export interface Host {
  now: Now; cores: number[]; load: number[]; up_for: number; memory_all: number; swap: number; swap_all: number
  disk: number; disk_all: number; top: Process[]; processes: number
}
export interface Port { port: number; pid: number | null; name: string; open: boolean }
export interface Service { name: string; about: string; state: string; detail: string; starts: boolean }
export interface Part { id: string; at: number; about: string; lines: string[] }
export interface Changed { path: string; how: 'new' | 'gone' | 'changed'; binary: boolean; parts: Part[] }
export interface GitView {
  status: { there: boolean; branch: string; upstream: string | null; ahead: number; behind: number; files: { path: string; state: string }[]; remote: string | null }
  log: { id: string; title: string; who: string; at: number }[]
  branches: { name: string; now: boolean; remote: boolean; at: number }[]
}
export interface Entry { name: string; folder: boolean; link: boolean; size: number; at: number }
export interface Skill { name: string; about: string; path: string; project: boolean }
export interface Device { id: Id; name: string; at: number; seen: number; this: boolean }
export interface Secrets { keys: Id[]; search: boolean; github: boolean }
export interface Whole {
  version: string; arch: string; now: number; since: number; about: About; config: Config; secrets: Secrets; projects: Project[]
  chats: Chat[]; apps: App[]; terms: Term[]; mcp: McpState[]; browser: boolean; sandbox: boolean
  views: View[]; agents: Agent[]; queue: Queue; schedules: Schedule[]; updates: Update[]
}
