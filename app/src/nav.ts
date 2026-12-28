/** Where the person is: one of five places, and pages on top of it. Back takes the top one away. */
import { useSyncExternalStore } from 'react'
import { hear, native } from './native'
import type { Id } from './types'

export type Tab = 'home' | 'chats' | 'projects' | 'browser' | 'server'
export type Page =
  /** One page for talking: without an id it is a new chat, in a project or in none. */
  | { page: 'chat'; id?: Id; project?: Id } | { page: 'helper'; id: Id; item: Id }
  | { page: 'newproject' } | { page: 'project'; id: Id; part?: string } | { page: 'file'; path: string; project?: Id } | { page: 'folder'; path: string; start?: string } | { page: 'commit'; project: Id; chat?: Id; commit?: string; title: string }
  | { page: 'changes'; project: Id; chat: Id } | { page: 'app'; id: Id }
  | { page: 'terminal'; id?: Id; folder?: string } | { page: 'log'; name: string } | { page: 'services' } | { page: 'processes' } | { page: 'ports' }
  | { page: 'settings' } | { page: 'agents' } | { page: 'agent'; id: string } | { page: 'shared' } | { page: 'queue' } | { page: 'schedules' } | { page: 'task'; kind: 'queue' | 'schedule'; id?: Id; text?: string } | { page: 'alerts' } | { page: 'updates' }
  | { page: 'endpoint'; id?: Id } | { page: 'model'; endpoint: Id; model: string } | { page: 'mcp'; name?: string } | { page: 'skill'; name?: string; project?: Id }
  | { page: 'models' } | { page: 'agentset' } | { page: 'github' } | { page: 'phone' } | { page: 'servers' } | { page: 'devices' } | { page: 'usage' } | { page: 'about' } | { page: 'licenses' } | { page: 'connect'; code?: string }

export type Placed = Page & { key: number; /** It took the place of another one without moving. */ still?: boolean }
export interface Place { tab: Tab; stack: Placed[]; way: 'in' | 'out' | 'over' }
let place: Place = { tab: 'home', stack: [], way: 'over' }
let keys = 0
const listeners = new Set<() => void>()
function set(now: Place) { place = now; listeners.forEach((run) => run()) }
export const usePlace = () => useSyncExternalStore((run) => { listeners.add(run); return () => listeners.delete(run) }, () => place)
export const here = () => place

const blur = () => (document.activeElement as HTMLElement | null)?.blur?.()
export const go = (page: Page) => { blur(); set({ ...place, stack: [...place.stack, { ...page, key: ++keys }], way: 'in' }) }
/** The page on top becomes another one, so that back does not come by it. */
export const instead = (page: Page) => set({ ...place, stack: [...place.stack.slice(0, -1), { ...page, key: ++keys, still: true }], way: 'over' })
/** A new chat got its first words: the page stays where it is and is now that chat. */
export const became = (id: Id) => set({ ...place, stack: [...(place.stack.at(-1)?.page === 'chat' ? place.stack.slice(0, -1) : place.stack), { page: 'chat', id, key: ++keys, still: true }], way: 'over' })
export const show = (tab: Tab) => { blur(); set({ tab, stack: [], way: 'over' }) }
export const home = () => set({ tab: 'home', stack: [], way: 'over' })
/** From outside, like a notification: straight there, with the first place behind it. */
export const jump = (page: Page) => set({ tab: 'home', stack: [{ ...page, key: ++keys }], way: 'over' })

/** Sheets and dialogs that lie over everything close first. */
const covers: (() => void)[] = []
export function cover(close: () => void) {
  covers.push(close)
  return () => { const at = covers.lastIndexOf(close); if (at >= 0) covers.splice(at, 1) }
}
export function back(): boolean {
  const close = covers.at(-1)
  if (close) { close(); return true }
  if (place.stack.length) { set({ ...place, stack: place.stack.slice(0, -1), way: 'out' }); return true }
  if (place.tab !== 'home') { show('home'); return true }
  return false
}
hear<null>('back', () => { if (!back()) native.leave() })
