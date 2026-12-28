/** Pieces that several pages show: an agent's row, a list of chats, and an update that is on its way. */
import { useEffect, useState } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { go } from '../nav'
import { act, ask, say, steady, useServer, useStore } from '../store'
import type { Chat } from '../types'
import { whoOf } from '../who'
import { ago, at, some } from '../words'
import { Nine } from './Nine'
import { Key, Sheet, useHold, Row } from './Ui'

const words = (chat: Chat) => (chat.mood === 'asking' ? chat.now || 'It waits for your answer' : chat.mood === 'failed' ? chat.now || 'It could not go on' : chat.mood === 'limited' ? chat.resume_at ? `Limit reached. Goes on ${at(chat.resume_at)}` : 'Limit reached' : chat.now || 'Nothing done yet')

export function ChatRow({ chat, onMore, where = true }: { chat: Chat; onMore?: () => void; where?: boolean }) {
  const server = useServer()
  const hold = useHold(onMore)
  const who = whoOf(server, chat.agent)
  const project = server?.projects.find((each) => each.id === chat.project)
  return <button type="button" className="agent-row" onClick={() => go({ page: 'chat', id: chat.id })} {...hold}>
    <Mark icon={who.icon} name={who.name} size={22} />
    <span className="agent-in"><b>{chat.fresh && <i className="fresh" />}{chat.title || 'New chat'}</b><small data-bad={chat.mood === 'failed' || chat.mood === 'limited'}>{words(chat)}</small>{where && (project || chat.copy || chat.helpers > 0) && <span className="agent-where">{[project?.name, chat.copy && 'in a copy', chat.helpers > 0 && some(chat.helpers, 'helper')].filter(Boolean).join(', ')}</span>}</span>
    <span className="agent-end">{chat.mood === 'asking' ? <em className="asks">Asks</em> : chat.mood === 'working' ? <Nine /> : <span>{ago(chat.at)}</span>}{chat.fresh && <span className="sr">New</span>}</span>
  </button>
}

/** Sends the program that came with the app to the server, which then goes on as that one. */
export function useUpdate() {
  const server = useServer()
  const carries = useStore((state) => state.phone.carries)
  const [at, setAt] = useState(-1)
  const all = server ? carries.sizes[server.arch] ?? 0 : 0
  const run = async () => {
    if (!server) return
    setAt(0)
    try {
      for (let from = 0; from < all;) {
        const data = native.program(server.arch, from)
        const next = from + Math.floor((data.length * 3) / 4) - (data.endsWith('==') ? 2 : data.endsWith('=') ? 1 : 0)
        if (next === from) throw new Error('The program in the app cannot be read')
        await steady('file.put', { path: '~/.harnex/bin/harnex.new', from, data, last: next >= all })
        from = next
        setAt(from / all)
      }
      setAt(1)
      await ask('server.update', { sha256: carries.sums[server.arch] }, 90_000)
      native.buzz('yes')
      say(`The server is now on ${carries.version}`)
    } catch (why) { say((why as Error).message, true) }
    setAt(-1)
  }
  return { at, run, able: all > 0, version: carries.version }
}
export function UpdateKey() {
  const { at, run, able } = useUpdate()
  const server = useServer()!
  if (!able) return <p>This app has no program for {server.arch}.</p>
  return <Key kind="main" busy={at >= 0} onClick={() => void run()}>{at < 0 ? 'Update the server' : at < 1 ? `Sending it, ${Math.round(at * 100)}%` : 'The server tries it'}</Key>
}
export const useBehind = () => { const server = useServer(), phone = useStore((state) => state.phone); return !!server && phone.android && phone.carries.version !== server.version }
export function Behind() {
  const behind = useBehind(), server = useServer(), phone = useStore((state) => state.phone)
  if (!behind || !server) return null
  if (phone.carries.version.localeCompare(server.version, undefined, { numeric: true }) < 0) return <section className="advice"><b>Your server is newer than this app</b><p>The app is {phone.carries.version}, the server is {server.version}. Install the newest app to use all of it.</p></section>
  return <section className="advice"><b>Your server needs an update</b><p>It has {server.version}, and this app comes with {phone.carries.version}. Agents that are at work go on afterwards.</p><UpdateKey /></section>
}

/** How much a terminal will show, near enough for a program that starts before it is on the screen. */
export const room = () => ({ cols: Math.max(30, Math.floor((innerWidth - 20) / (Number(localStorage.getItem('term-size') ?? 13) * 0.602))), rows: Math.max(12, Math.floor((innerHeight - 190) / 18)) })
/** Starts a job for an agent and shows it in a terminal: getting it, signing in, or the program itself. */
export async function runAgent(id: string, what: 'install' | 'remove' | 'login' | 'logout' | 'open', more: { chat?: string; folder?: string } = {}) {
  const term = await act<{ id: string }>('agent.run', { id, what, ...room(), ...more })
  if (term) go({ page: 'terminal', id: term.id })
}

/** One of many, in a sheet with a way to find it. */
export function Choose({ open, onClose, title, all, now, onPick }: { open: boolean; onClose: () => void; title: string; all: { id: string; name: string; about?: string }[]; now?: string; onPick: (id: string) => void }) {
  const [find, setFind] = useState('')
  useEffect(() => { if (open) setFind('') }, [open])
  const shown = all.filter((each) => `${each.name} ${each.about ?? ''}`.toLowerCase().includes(find.toLowerCase()))
  return <Sheet open={open} onClose={onClose} title={title} tall={all.length > 9}>{all.length > 9 && <label className="find"><Icon name="search" size={18} /><span className="sr">Find</span><input value={find} placeholder="Find" autoCapitalize="none" onChange={(event) => setFind(event.target.value)} /></label>}<div className="rows">{shown.slice(0, 300).map((each) => <Row key={each.id} title={each.name} about={each.about} chosen={each.id === now} onClick={() => { onClose(); onPick(each.id) }} />)}{!shown.length && <Row title="Nothing like that" />}</div></Sheet>
}
