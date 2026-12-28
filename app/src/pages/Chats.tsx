/** Every chat there was, the newest first. */
import { motion } from 'motion/react'
import { useMemo, useState } from 'react'
import { Icon } from '../icons'
import { native } from '../native'
import { go, show } from '../nav'
import { ChatsDrop } from '../parts/Drop'
import { Bare, Key, None, SPRING } from '../parts/Ui'
import { ChatRow } from '../parts/Work'
import { useServer } from '../store'
import type { Chat } from '../types'
import { whoOf } from '../who'
import { some } from '../words'
import { ChatDeeds } from './Chat'

const DAY = 86_400_000
/** Under which day it goes. */
function when(at: number) {
  const today = new Date().setHours(0, 0, 0, 0)
  if (at >= today) return 'Today'
  if (at >= today - DAY) return 'Yesterday'
  if (at >= today - 6 * DAY) return 'This week'
  const date = new Date(at), now = new Date()
  return date.toLocaleDateString(undefined, { month: 'long', ...(date.getFullYear() !== now.getFullYear() && { year: 'numeric' }) })
}

export function ChatList({ chats, where = true, finding }: { chats: Chat[]; where?: boolean; /** What was looked for may be among those that were put away. */ finding?: boolean }) {
  const [more, setMore] = useState<Chat | null>(null)
  const [open, setOpen] = useState(false)
  const parts = useMemo(() => {
    const all = [...chats].sort((a, b) => b.at - a.at)
    const first = (chat: Chat) => (chat.mood === 'asking' ? 'Waits for you' : chat.mood === 'working' ? 'At work' : chat.mood === 'limited' ? 'Waits for its limit' : '')
    const named = new Map<string, Chat[]>()
    for (const name of ['Waits for you', 'At work', 'Waits for its limit']) named.set(name, all.filter((chat) => first(chat) === name))
    for (const chat of all) if (!first(chat) && !chat.archived) { const name = when(chat.at); if (!named.has(name)) named.set(name, []); named.get(name)!.push(chat) }
    return [...named].filter(([, chats]) => chats.length)
  }, [chats])
  const away = chats.filter((chat) => chat.archived && chat.mood !== 'asking' && chat.mood !== 'working').sort((a, b) => b.at - a.at)
  const list = (all: Chat[]) => <div className="rows">{all.map((chat) => <ChatRow key={chat.id} chat={chat} where={where} onMore={() => setMore(chat)} />)}</div>
  return <>
    {parts.map(([name, chats]) => <section key={name} className="group"><h2>{name}</h2>{list(chats)}</section>)}
    {away.length > 0 && <section className="group">{finding ? <h2>Put away</h2> : <button type="button" className="did-key" style={{ padding: '0 6px' }} aria-expanded={open} onClick={() => setOpen(!open)}><span>{some(away.length, 'chat')} put away</span><Icon name="right" size={11} /></button>}{(open || finding) && list(away)}</section>}
    <p className="about">Press and hold a chat for more.</p>
    {more && <Held chat={more} onClose={() => setMore(null)} />}
  </>
}
function Held({ chat, onClose }: { chat: Chat; onClose: () => void }) {
  const [open, setOpen] = useState(true)
  return <ChatDeeds chat={chat} open={open} onClose={() => { setOpen(false); setTimeout(onClose, 12_000) }} />
}

export default function Chats() {
  const server = useServer()!
  const [find, setFind] = useState<string | null>(null)
  const [chosen, setOnly] = useState('all')
  const wanted = find?.trim().toLowerCase()
  // What was chosen may be gone since, with its last chat.
  const only = chosen === 'all' || server.chats.some((chat) => chat.project === chosen) ? chosen : 'all'
  const parts = new Set(server.chats.map((chat) => chat.project)).size
  const nameOf = (chat: Chat) => server.projects.find((project) => project.id === chat.project)?.name ?? ''
  const fits = (chat: Chat) => !wanted || `${chat.title} ${nameOf(chat)} ${chat.now} ${whoOf(server, chat.agent).name}`.toLowerCase().includes(wanted)
  const chats = server.chats.filter((chat) => (only === 'all' || chat.project === only) && fits(chat))
  const elsewhere = only !== 'all' && wanted ? server.chats.filter(fits).length : 0
  // A new one starts where the person is looking.
  const start = () => (only === 'all' ? show('home') : go({ page: 'chat', project: only }))
  return <>
    <header className="top"><h1>{parts > 1 ? <ChatsDrop value={only} onPick={(next) => { native.buzz('tick'); setOnly(next) }} /> : 'Chats'}</h1>{(server.chats.length > 4 || find !== null) && <Bare icon={find === null ? 'search' : 'close'} label={find === null ? 'Find a chat' : 'Stop looking'} onClick={() => setFind(find === null ? '' : null)} />}<Bare icon="plus" label="New chat" onClick={start} /></header>
    {find !== null && <motion.div className="find-in" initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: 'auto' }} transition={SPRING}><label className="find"><Icon name="search" size={18} /><span className="sr">Find a chat</span><input autoFocus value={find} placeholder={only === 'all' ? 'Name, project, agent or what it did' : 'Name, agent or what it did'} onChange={(event) => setFind(event.target.value)} /></label></motion.div>}
    <div className="scroll"><motion.div key={only} initial={{ opacity: 0, y: 14 }} animate={{ opacity: 1, y: 0 }} transition={SPRING}>
      {!server.chats.length ? <None icon="history" title="No chats yet" keys={<Key kind="main" onClick={() => show('home')}>Start one</Key>}>Everything you talked about with an agent is kept here, on your server.</None>
        : !chats.length ? <None icon="search" title="Nothing like that" keys={elsewhere > 0 && <Key kind="main" onClick={() => setOnly('all')}>Show {elsewhere} in all chats</Key>} /> : <ChatList chats={chats} where={only === 'all'} finding={!!wanted} />}
    </motion.div></div>
  </>
}
