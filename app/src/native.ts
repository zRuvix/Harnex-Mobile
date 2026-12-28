/** The Android side. In a plain browser, which is how the pages are tested, a small stand-in takes its place. */
export interface SavedServer { id: string; name: string; host: string; user: string }
export interface Phone {
  version: string; android: boolean; sdk: number; model: string
  servers: SavedServer[]; active: string | null
  notify: { on: boolean; allowed: boolean; done: boolean; asks: boolean; alerts?: boolean; quiet: boolean }
  lock: boolean; canLock: boolean; awake: boolean
  /** The versions of the server programs that came with the app. */
  carries: { version: string; sizes: Record<string, number>; sums: Record<string, string> }
}

interface Bridge {
  phone(): string
  send(text: string): void
  open(id: string): void
  retry(): void
  pair(code: string, name: string): void
  setup(json: string): void
  answer(yes: boolean): void
  cancel(): void
  forget(id: string): void
  change(id: string, json: string): void
  preview(port: number, path: string, title: string): void
  browse(url: string): void
  copy(text: string): void
  paste(): string
  share(text: string): void
  buzz(kind: string): void
  saveOpen(name: string, mime: string): string
  saveWrite(id: string, data: string): boolean
  saveClose(id: string, good: boolean): string
  shareOpen?(name: string): string
  shareClose?(id: string, good: boolean): boolean
  notify(json: string): void
  lock(on: boolean): void
  awake(on: boolean): void
  keyboard(kind: string): void
  program(arch: string, from: number): string
  ready(): void
  leave(): void
}
declare global { interface Window { HarnexNative?: Bridge; harnexOn?: (kind: string, data: unknown) => void } }

const bridge = window.HarnexNative
export const isPhone = !!bridge
type Hear = (data: never) => void
const hears = new Map<string, Set<Hear>>()
export function hear<T>(kind: string, run: (data: T) => void) {
  if (!hears.has(kind)) hears.set(kind, new Set())
  hears.get(kind)!.add(run as Hear)
  return () => { hears.get(kind)!.delete(run as Hear) }
}
export const tell = (kind: string, data: unknown) => hears.get(kind)?.forEach((run) => run(data as never))
window.harnexOn = tell

const query = new URLSearchParams(location.search)
/** Only for tests in a browser: talks to a server without SSH in between. */
const direct = query.get('server')
let socket: WebSocket | undefined
let tries = 0
function connect() {
  tell('link', { state: 'connecting' })
  socket = new WebSocket(direct!)
  const mine = socket
  mine.onopen = () => mine.send(JSON.stringify({ i: -1, m: 'auth', p: { device: query.get('device'), token: query.get('token') } }))
  mine.onmessage = (event) => {
    const value = JSON.parse(event.data)
    if (value.i === -1) {
      if (value.e) return tell('link', { state: 'refused', why: value.e.message })
      tries = 0
      tell('hello', value.r.state)
    } else tell('text', event.data)
  }
  mine.onclose = () => { if (socket !== mine) return; tell('link', { state: 'waiting', why: 'The connection broke' }); setTimeout(() => socket === mine && connect(), Math.min(400 * 2 ** tries++, 8000)) }
}
const standIn: Phone = {
  version: '1.3.0', android: false, sdk: 0, model: 'Browser', servers: direct ? [{ id: 's1', name: 'My server', host: '203.0.113.7', user: 'ubuntu' }] : [], active: direct ? 's1' : null,
  notify: { on: true, allowed: true, done: true, asks: true, alerts: true, quiet: false }, lock: false, canLock: true, awake: false, carries: { version: '1.3.0', sizes: {}, sums: {} },
}

export const phone = (): Phone => (bridge ? JSON.parse(bridge.phone()) : standIn)
export const native = {
  send: (text: string) => (bridge ? bridge.send(text) : socket?.readyState === 1 && socket.send(text)),
  open: (id: string) => bridge?.open(id),
  retry: () => (bridge ? bridge.retry() : direct && socket?.readyState !== 1 && connect()),
  pair: (code: string, name: string) => bridge ? bridge.pair(code, name) : tell('setup', { step: 'failed', why: 'Pairing works on the phone only' }),
  setup: (json: object) => bridge ? bridge.setup(JSON.stringify(json)) : tell('setup', { step: 'failed', why: 'This works on the phone only' }),
  answer: (yes: boolean) => bridge?.answer(yes),
  cancel: () => bridge?.cancel(),
  forget: (id: string) => bridge?.forget(id),
  change: (id: string, json: object) => bridge?.change(id, JSON.stringify(json)),
  preview: (port: number, path = '/', title = '') => (bridge ? bridge.preview(port, path || '/', title) : void window.open(`http://127.0.0.1:${port}${path || '/'}`)),
  browse: (url: string) => (bridge ? bridge.browse(url) : void window.open(url, '_blank', 'noopener')),
  copy: (text: string) => (bridge ? bridge.copy(text) : void navigator.clipboard?.writeText(text).catch(() => {})),
  paste: async () => (bridge ? bridge.paste() : (await navigator.clipboard?.readText().catch(() => '')) ?? ''),
  share: (text: string) => bridge?.share(text),
  buzz: (kind: 'tick' | 'yes' | 'no') => bridge?.buzz(kind),
  save: bridge && { open: (name: string, mime: string) => bridge.saveOpen(name, mime), write: (id: string, data: string) => bridge.saveWrite(id, data), close: (id: string, good: boolean) => bridge.saveClose(id, good) },
  /** A file for another app of this phone. */
  give: bridge?.shareOpen && { open: (name: string) => bridge.shareOpen!(name), write: (id: string, data: string) => bridge.saveWrite(id, data), close: (id: string, good: boolean) => bridge.shareClose!(id, good) },
  notify: (set: object) => bridge?.notify(JSON.stringify(set)),
  lock: (on: boolean) => bridge?.lock(on),
  awake: (on: boolean) => bridge?.awake(on),
  keyboard: (kind: 'text' | 'raw') => bridge?.keyboard(kind),
  program: (arch: string, from: number) => bridge?.program(arch, from) ?? '',
  ready: () => (bridge ? bridge.ready() : direct && connect()),
  leave: () => bridge?.leave(),
}
if (!isPhone) Object.assign(window, { drop: () => socket?.close() })
