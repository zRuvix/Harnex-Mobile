/** Small things said in words. */
export const ago = (at: number, now = Date.now()) => {
  const minutes = Math.floor((now - at) / 60_000)
  if (minutes < 1) return 'now'
  if (minutes < 60) return `${minutes} min`
  if (minutes < 60 * 24) return `${Math.floor(minutes / 60)} h`
  if (minutes < 60 * 24 * 7) return `${Math.floor(minutes / 1440)} d`
  return new Date(at).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}
export const lasted = (ms: number) => { const s = Math.round(ms / 1000); return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m` }
export const upFor = (seconds: number) => { const days = Math.floor(seconds / 86400), hours = Math.floor((seconds % 86400) / 3600); return days ? `${days} d ${hours} h` : hours ? `${hours} h ${Math.floor((seconds % 3600) / 60)} min` : `${Math.floor(seconds / 60)} min` }
export const size = (bytes: number) => { const units = ['B', 'KB', 'MB', 'GB', 'TB']; let at = 0; while (bytes >= 1000 && at < 4) { bytes /= 1024; at++ } return `${bytes >= 100 || at === 0 ? Math.round(bytes) : bytes.toFixed(1)} ${units[at]}` }
export const count = (n: number) => (n < 1000 ? `${n}` : n < 1e6 ? `${(n / 1000).toFixed(n < 1e4 ? 1 : 0)}K` : `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)}M`)
export const some = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`
export const money = (n: number) => (n === 0 ? '$0' : n < 0.01 ? 'under $0.01' : `$${n.toFixed(2)}`)
export const when = (at: number) => new Date(at).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: 'numeric', minute: '2-digit' })
export const last = (path: string) => path.replace(/\/+$/, '').split('/').pop() || '/'
export const folderOf = (path: string) => path.replace(/\/+$/, '').split('/').slice(0, -1).join('/') || '/'
export const short = (path: string, home?: string) => (home && path.startsWith(home) ? `~${path.slice(home.length)}` : path)

/** Each agent has a color, always the same one. */
const COLORS = ['#ff9a5c', '#7be08f', '#7cc0ff', '#ffd84d', '#c9a2ff', '#ff8fc0', '#5fe3d3', '#b8e65c']
export const colorOf = (id: string) => { let sum = 0; for (const letter of id) sum = (sum * 31 + letter.charCodeAt(0)) >>> 0; return COLORS[sum % COLORS.length] }
export const MODES = [
  { id: 'plan', name: 'Plan', icon: 'bulb', about: 'Looks around and makes a plan. Changes nothing.' },
  { id: 'ask', name: 'Ask first', icon: 'question', about: 'Asks before every change and every command.' },
  { id: 'auto', name: 'Auto', icon: 'shield', about: 'Works freely inside the project, in a sandbox. Asks before anything beyond it.' },
  { id: 'full', name: 'Full access', icon: 'bolt', about: 'Does everything without asking, on the whole server.' },
] as const
export const EFFORTS = [
  { id: 'auto', name: 'Usual', about: 'What the model does by itself' }, { id: 'low', name: 'Quick', about: 'Thinks little, answers fast' }, { id: 'medium', name: 'Balanced', about: 'Thinks a bit' },
  { id: 'high', name: 'Careful', about: 'Thinks longer, for hard work' }, { id: 'max', name: 'Most', about: 'Thinks as much as it can. Slow, and it costs more' },
] as const
/** A time that comes, or one that was: "at 14:30", "tomorrow at 9:00", "on 3 Jan at 9:00". */
export const at = (time: number, now = Date.now()) => {
  const day = (when: number) => new Date(when).toDateString(), clock = new Date(time).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
  return day(time) === day(now) ? `at ${clock}` : day(time) === day(now + 86_400_000) ? `tomorrow at ${clock}` : time > now && time < now + 6 * 86_400_000 ? `on ${new Date(time).toLocaleDateString(undefined, { weekday: 'long' })} at ${clock}` : `on ${new Date(time).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })} at ${clock}`
}
export const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']
/** A skill's name, as a person would say it. */
export const spoken = (name: string) => { const words = name.replace(/[-_]+/g, ' '); return words[0].toUpperCase() + words.slice(1) }
