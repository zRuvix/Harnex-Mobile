/** Files for a message. They go to the server while the person still writes, one after the other. */
import { useSyncExternalStore } from 'react'
import { once, say, steady, tellServer } from '../store'
import type { Id } from '../types'

export interface Held { id: Id; name: string; size: number; at: number; state: 'waits' | 'sends' | 'there' | 'failed'; why?: string }
export const PIECE = 384 * 1024
export const letters = (bytes: Uint8Array) => { let text = ''; for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000)); return btoa(text) }
/** A piece of a file of this phone. It can be gone by now, or on a card that was taken out. */
export async function piece(file: File, at: number) {
  try { return new Uint8Array(await file.slice(at, at + PIECE).arrayBuffer()) } catch { throw new Error('The phone could not read it') }
}

// Each place to write has its own, so that they are still there after a look at another page.
const all = new Map<string, Held[]>()
const files = new Map<Id, File>()
const listeners = new Set<() => void>()
const NONE: Held[] = []
export const heldIn = (name: string) => all.get(name) ?? NONE
export const useHeld = (name: string) => useSyncExternalStore((run) => { listeners.add(run); return () => listeners.delete(run) }, () => heldIn(name))
function put(name: string, now: Held[]) { if (now.length) all.set(name, now); else all.delete(name); listeners.forEach((run) => run()) }
function change(id: Id, more: Partial<Held>) { for (const [name, held] of all) if (held.some((each) => each.id === id)) put(name, held.map((each) => (each.id === id ? { ...each, ...more } : each))) }
const find = (test: (each: Held) => boolean) => [...all.values()].flat().find(test)

let busy = false
async function run() {
  if (busy) return
  busy = true
  for (let next; (next = find((each) => each.state === 'waits'));) {
    const { id } = next, file = files.get(id)!
    change(id, { state: 'sends', why: undefined })
    try {
      let at = next.at
      do {
        const bytes = await piece(file, at)
        if (!bytes.length && file.size > at) throw new Error('The phone could not read it')
        // The server says how much it has, so nothing is sent twice and nothing is left out after the line broke.
        at = await steady<number>('give.piece', { id, from: at, data: letters(bytes), size: file.size })
        if (!files.has(id)) break
        change(id, { at })
      } while (at < file.size)
      if (files.has(id)) { change(id, { state: 'there' }); files.delete(id) } else tellServer('give.drop', { id })
    } catch (why) { change(id, { state: 'failed', why: (why as Error).message }) }
  }
  busy = false
}

const MOST = 20
export function give(name: string, list: File[]) {
  const held = heldIn(name), room = MOST - held.length
  if (list.length > room) say(`${MOST} files fit into one message`, true)
  const fresh = list.slice(0, room).map((file): Held => { const id = once(); files.set(id, file); return { id, name: file.name || 'file', size: file.size, at: 0, state: 'waits' } })
  put(name, [...held, ...fresh])
  void run()
}
export function again(id: Id) { if (files.has(id)) { change(id, { state: 'waits' }); void run() } }
export function drop(name: string, id: Id) {
  const one = heldIn(name).find((each) => each.id === id)
  files.delete(id)
  put(name, heldIn(name).filter((each) => each.id !== id))
  if (one && one.state !== 'sends' && one.at > 0) tellServer('give.drop', { id })
}
/** They go with a message now. */
export function hand(name: string) { const held = heldIn(name).filter((each) => each.state === 'there').map(({ id, name, size }) => ({ id, name, size })); put(name, []); return held }
/** The message did not get through, so they wait where it was written. */
export const bring = (name: string, back: { id: Id; name: string; size: number }[]) => put(name, [...heldIn(name), ...back.map((each): Held => ({ ...each, at: each.size, state: 'there' }))])
