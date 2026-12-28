/** Everything the app knows, and the one way to ask the server for something. */
import { useSyncExternalStore } from 'react'
import { hear, native, phone, type Phone } from './native'
import type { Given, Agent, App, Chat, Config, Endpoint, Host, Id, Item, McpState, Model, Now, Pick, Project, Queue, Schedule, Secrets, Term, Update, View, Whole } from './types'

export type Link = { state: 'off' | 'connecting' | 'on' | 'waiting' | 'refused'; why?: string }
export interface Talk { items: Item[]; more: boolean; loaded: boolean }
export interface Unsent { once: string; text: string; images: { mime: string; data: string }[]; files?: Given[]; failed?: string }
interface World {
  phone: Phone; link: Link; server: Whole | null
  talks: Record<Id, Talk>; unsent: Record<Id, Unsent[]>
  host: Host | null; history: Now[]
  toast: { id: number; text: string; bad: boolean; undo?: () => void } | null
}

let world: World = { phone: phone(), link: { state: 'off' }, server: null, talks: {}, unsent: {}, host: null, history: [], toast: null }
const listeners = new Set<() => void>()
export const get = () => world
export function set(change: Partial<World>) { world = { ...world, ...change }; listeners.forEach((run) => run()) }
const setServer = (change: Partial<Whole>) => world.server && set({ server: { ...world.server, ...change } })
export function useStore<T>(pick: (world: World) => T): T {
  return useSyncExternalStore((run) => { listeners.add(run); return () => listeners.delete(run) }, () => pick(world))
}
const NONE: never[] = []
export const useServer = () => useStore((state) => state.server)
export const useChat = (id: Id) => useStore((state) => state.server?.chats.find((chat) => chat.id === id))
export const useProject = (id: Id) => useStore((state) => state.server?.projects.find((project) => project.id === id))
export const useTalk = (id: Id) => useStore((state) => state.talks[id])
export const useUnsent = (id: Id) => useStore((state) => state.unsent[id] ?? NONE)
export const useOn = () => useStore((state) => state.link.state === 'on')

export const modelOf = (config: Config, pick: Pick): { endpoint: Endpoint; model: Model } | undefined => {
  const endpoint = config.endpoints.find((each) => each.id === pick.endpoint)
  const model = endpoint?.models.find((each) => each.id === pick.model)
  return endpoint && model && { endpoint, model }
}
export const nameOf = (model: Model) => model.name || model.id.split('/').pop()!

let toasts = 0
export function say(text: string, bad = false, undo?: () => void) {
  const id = ++toasts
  set({ toast: { id, text, bad, undo } })
  setTimeout(() => world.toast?.id === id && set({ toast: null }), undo || bad ? 5200 : 2600)
}

// Asking -------------------------------------------------------------------------------

export class Lost extends Error {}
class Slow extends Error {}
let next = 1
const open = new Map<number, { yes: (value: never) => void; no: (why: Error) => void; timer: number }>()

export function ask<T = null>(what: string, more: object = {}, most = 60_000): Promise<T> {
  if (world.link.state !== 'on') return Promise.reject(new Lost('There is no connection to the server right now'))
  return new Promise<T>((yes, no) => {
    const id = next++
    const timer = window.setTimeout(() => { open.delete(id); no(new Slow('The server took too long to answer')) }, most)
    open.set(id, { yes, no, timer })
    native.send(JSON.stringify({ i: id, m: what, p: more }))
  })
}
/** Asks, and says so when it did not work. */
export async function act<T = null>(what: string, more: object = {}, most?: number): Promise<T | undefined> {
  try { return await ask<T>(what, more, most) } catch (why) { say((why as Error).message, true); return undefined }
}
const online = () => new Promise<void>((yes) => { if (world.link.state === 'on') return yes(); const run = () => { if (world.link.state === 'on') { listeners.delete(run); yes() } }; listeners.add(run) })
/** Asks until there is an answer. After the line broke it waits for the next one. Only for what may be asked twice. */
export async function steady<T = null>(what: string, more: object = {}, most = 45_000): Promise<T> {
  for (let slow = 0; ;) {
    await online()
    try { return await ask<T>(what, more, most) } catch (why) { if (!(why instanceof Lost) && !(why instanceof Slow && ++slow < 4)) throw why }
  }
}
export const tellServer = (what: string, more: object) => native.send(JSON.stringify({ i: 0, m: what, p: more }))

function lose(why: string) {
  for (const { no, timer } of open.values()) { clearTimeout(timer); no(new Lost(why)) }
  open.clear()
}

// What is looked at. It is asked for again when the line comes back. ---------------------

interface Look { more: () => object; first?: (value: never) => void; hear?: (event: never) => void }
const looks = new Map<string, Look>()
/** Watches something until the answer is called. `first` gets how it is, `hear` what comes after. */
export function look<F, E>(topic: string, first?: (value: F) => void, hear?: (event: E) => void, more: () => object = () => ({})) {
  const mine: Look = { more, first: first as Look['first'], hear: hear as Look['hear'] }
  looks.set(topic, mine)
  if (world.link.state === 'on') start(topic, mine)
  return () => { if (looks.get(topic) === mine) { looks.delete(topic); if (world.link.state === 'on') void ask('off', { topic }).catch(() => {}) } }
}
const start = (topic: string, look: Look) => void ask<never>('on', { topic, ...look.more() }).then((value) => { if (looks.get(topic) === look) look.first?.(value) }, (why: Error) => { if (!(why instanceof Lost)) say(why.message, true) })

// What the server says by itself ------------------------------------------------------------

function put(id: Id, change: (talk: Talk) => Talk) {
  const talk = world.talks[id]
  if (talk) set({ talks: { ...world.talks, [id]: change(talk) } })
}
export function merge(items: Item[], fresh: Item[]) {
  if (!fresh.length) return items
  const all = [...items]
  for (const item of fresh) {
    const at = all.findLastIndex((each) => each.id === item.id)
    if (at < 0) all.push(item)
    else if (all[at].rev <= item.rev) all[at] = item
  }
  return all
}

/** Words come in one by one. They are shown together, once per picture on the screen. */
const typed = new Map<string, { chat: Id; item: Id; text: string }>()
let painting = 0
function paint() {
  painting = 0
  const chats = new Map<Id, Map<Id, string>>()
  for (const { chat, item, text } of typed.values()) { if (!chats.has(chat)) chats.set(chat, new Map()); chats.get(chat)!.set(item, text) }
  typed.clear()
  for (const [chat, more] of chats) put(chat, (talk) => ({ ...talk, items: talk.items.map((item) => more.has(item.id) && 'text' in item ? { ...item, text: item.text + more.get(item.id)! } as Item : item) }))
}

type Told =
  | { ev: 'chat'; chat: Chat } | { ev: 'gone'; chat: Id } | { ev: 'item'; chat: Id; item: Item } | { ev: 'more'; chat: Id; item: Id; text: string } | { ev: 'back'; chat: Id; items: Id[] }
  | { ev: 'projects'; projects: Project[] } | { ev: 'config'; config: Config; secrets: Secrets; mcp: McpState[]; agents: Agent[] } | { ev: 'news'; news: { kind: string; chat: Id; title: string; text: string } }
  | { ev: 'app'; app: App } | { ev: 'apps'; apps: App[] } | { ev: 'terms'; terms: Term[] } | { ev: 'host'; state: Host } | { ev: 'lost' } | { ev: 'removed' } | { ev: 'devices' }
  | { ev: 'agents'; agents: Agent[] } | { ev: 'later'; queue: Queue; schedules: Schedule[] } | { ev: 'views'; views: View[] } | { ev: 'updated'; updates: Update[] } | { ev: 'browser'; there: boolean }
  | { ev: 'term'; id: Id } | { ev: 'view'; id: Id } | { ev: 'log'; id: Id } | { ev: 'output'; id: Id }

function told(event: Told) {
  const server = world.server
  if (!server) return
  switch (event.ev) {
    case 'chat': {
      const chats = server.chats.some((chat) => chat.id === event.chat.id) ? server.chats.map((chat) => (chat.id === event.chat.id ? event.chat : chat)) : [...server.chats, event.chat]
      return setServer({ chats })
    }
    case 'gone': return setServer({ chats: server.chats.filter((chat) => chat.id !== event.chat) })
    case 'item': {
      // The whole text is in it, so what was not shown yet is not needed any more.
      typed.delete(`${event.chat}/${event.item.id}`)
      return put(event.chat, (talk) => ({ ...talk, items: merge(talk.items, [event.item]) }))
    }
    case 'more': {
      const key = `${event.chat}/${event.item}`
      typed.set(key, { chat: event.chat, item: event.item, text: (typed.get(key)?.text ?? '') + event.text })
      if (!painting) painting = requestAnimationFrame(paint)
      return
    }
    case 'back': return put(event.chat, (talk) => ({ ...talk, items: talk.items.filter((item) => !event.items.includes(item.id) && !event.items.includes(item.under ?? '')) }))
    case 'projects': return setServer({ projects: event.projects })
    case 'config': return setServer({ config: event.config, secrets: event.secrets, mcp: event.mcp, agents: event.agents })
    case 'agents': return setServer({ agents: event.agents })
    case 'later': return setServer({ queue: event.queue, schedules: event.schedules })
    case 'views': return setServer({ views: event.views })
    case 'updated': return setServer({ updates: event.updates })
    case 'browser': return setServer({ browser: event.there })
    case 'app': return setServer({ apps: server.apps.some((app) => app.id === event.app.id) ? server.apps.map((app) => (app.id === event.app.id ? event.app : app)) : [...server.apps, event.app] })
    case 'apps': return setServer({ apps: event.apps })
    case 'terms': return setServer({ terms: event.terms })
    case 'host': return set({ host: event.state, history: [...world.history.filter((now) => now.at > event.state.now.at - 3_600_000), event.state.now].slice(-1000) })
    case 'lost': return void refresh()
    case 'term': case 'log': case 'view': case 'output': { looks.get(`${event.ev === 'output' ? 'app' : event.ev}:${event.id}`)?.hear?.(event as never); return }
  }
}

async function refresh() {
  try { set({ server: whole(await ask<Whole>('state')) }); for (const id of Object.keys(world.talks)) void catchUp(id) } catch { /* It comes with the next hello. */ }
}

hear<string>('text', (text) => {
  const value = JSON.parse(text)
  if (value.ev) return told(value)
  const waiting = open.get(value.i)
  if (!waiting) return
  open.delete(value.i)
  clearTimeout(waiting.timer)
  if (value.e) waiting.no(new Error(value.e.message))
  else waiting.yes(value.r as never)
})
/** A server from before this version knows less. The pages that need the rest ask for an update. */
const whole = (server: Whole): Whole => ({ ...server, agents: server.agents ?? [], queue: server.queue ?? { jobs: [], paused: false }, schedules: server.schedules ?? [], views: server.views ?? [], updates: server.updates ?? [] })
/** Whether the server is at least this version. */
export const knows = (server: Whole | null, version: string) => !!server && server.version.localeCompare(version, undefined, { numeric: true }) >= 0
export const isOld = (server: Whole | null) => !!server && server.config.shared === undefined
hear<Whole>('hello', (said) => {
  const server = whole(said)
  lose('The connection was made anew')
  set({ link: { state: 'on' }, server, phone: phone() })
  for (const [topic, each] of looks) start(topic, each)
  for (const id of Object.keys(world.talks)) void catchUp(id)
  for (const id of Object.keys(world.unsent)) void sendAll(id)
  // Tasks by the clock start at the hour of the person, wherever they are.
  if (!isOld(server)) tellServer('zone', { zone: -new Date().getTimezoneOffset() })
})
hear<Link>('link', (link) => { if (link.state !== 'on') lose(link.why ?? 'The connection broke'); set({ link }) })
hear<null>('phone', () => {
  const now = phone()
  // Another server is another world.
  const other = now.active !== world.phone.active
  set({ phone: now, ...(other && { server: null, talks: {}, unsent: {}, host: null, history: [] }) })
})

// Chats --------------------------------------------------------------------------------

interface Items { chat: Chat; items: Item[]; more: boolean }
/** Loads a chat, or what is new in it since the last time. */
export async function catchUp(id: Id) {
  const talk = world.talks[id]
  if (!talk) set({ talks: { ...world.talks, [id]: { items: [], more: false, loaded: false } } })
  const since = talk?.loaded ? Math.max(0, ...talk.items.map((item) => item.rev)) : 0
  try {
    const got = await ask<Items>('chat.items', { id, since })
    // After a restart of the server, or when things were taken back, the numbers may not fit any more.
    const whole = !since || got.chat.rev < since
    const fresh = whole && since ? await ask<Items>('chat.items', { id, since: 0 }) : got
    put(id, (now) => (whole ? { items: fresh.items, more: fresh.more, loaded: true } : { ...now, items: merge(now.items, got.items) }))
  } catch (why) { if (!(why instanceof Lost)) say((why as Error).message, true) }
}
export async function older(id: Id) {
  const first = world.talks[id]?.items.find((item) => !item.under)
  if (!first) return
  const got = await act<Items>('chat.items', { id, before: first.id })
  if (got) put(id, (talk) => ({ ...talk, items: [...got.items.filter((item) => !talk.items.some((each) => each.id === item.id)), ...talk.items], more: got.more }))
}

export const once = () => `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`
const sending = new Set<Id>()
/** What was said is kept until the server has it, also when the line is gone for a while. */
export function tell(id: Id, text: string, images: Unsent['images'] = [], files: Given[] = []) {
  set({ unsent: { ...world.unsent, [id]: [...(world.unsent[id] ?? []), { once: once(), text, images, files }] } })
  void sendAll(id)
}
export const unsay = (id: Id, name: string) => { const left = (world.unsent[id] ?? []).filter((each) => each.once !== name); const { [id]: _, ...rest } = world.unsent; set({ unsent: left.length ? { ...rest, [id]: left } : rest }) }
export async function sendAll(id: Id) {
  if (sending.has(id)) return
  sending.add(id)
  try {
    for (let first; (first = world.unsent[id]?.find((each) => !each.failed)) && world.link.state === 'on';) {
      try { await ask('chat.say', { id, text: first.text, images: first.images, files: first.files, once: first.once }); unsay(id, first.once) } catch (why) {
        if (why instanceof Lost) break
        const name = first.once
        set({ unsent: { ...world.unsent, [id]: world.unsent[id].map((each) => (each.once === name ? { ...each, failed: (why as Error).message } : each)) } })
      }
    }
  } finally { sending.delete(id) }
}

export async function saveConfig(change: Partial<Config>) {
  const config = world.server?.config
  if (!config) return false
  const before = config
  setServer({ config: { ...config, ...change } })
  try { await ask('config.set', { ...config, ...change }); return true } catch (why) { setServer({ config: before }); say((why as Error).message, true); return false }
}
