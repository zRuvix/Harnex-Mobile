/** A list that opens right under what was pressed. */
import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { Icon } from '../icons'
import { cover, go } from '../nav'
import { useServer } from '../store'
import type { Id, Project } from '../types'
import { short, some } from '../words'
import { Nine } from './Nine'
import { Row, SPRING } from './Ui'

export function Drop({ label, className, children, inside }: { label: string; className?: string; children: ReactNode; inside: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false)
  const key = useRef<HTMLButtonElement>(null)
  const box = useRef<HTMLDivElement>(null)
  const [at, setAt] = useState({ top: 0, left: 0, most: 400 })
  useLayoutEffect(() => { if (!open) return; const place = key.current!.getBoundingClientRect(); setAt({ top: place.bottom + 6, left: Math.max(10, Math.min(place.left, innerWidth - 330)), most: innerHeight - place.bottom - 24 }) }, [open])
  useEffect(() => {
    if (!open) return
    const uncover = cover(() => setOpen(false))
    const chosen = box.current?.querySelector<HTMLElement>('[aria-current]')
    // With many of them, the chosen one is not always among the first.
    if (chosen && box.current) box.current.scrollTop = Math.max(0, chosen.getBoundingClientRect().top - box.current.getBoundingClientRect().top - 120)
    const timer = setTimeout(() => (chosen ?? box.current?.querySelector('button'))?.focus({ preventScroll: true }), 30); return () => { clearTimeout(timer); uncover(); key.current?.focus({ preventScroll: true }) }
  }, [open])
  return <>
    <button ref={key} type="button" className={className} aria-haspopup="true" aria-expanded={open} aria-label={label} onClick={() => setOpen(!open)}>{children}</button>
    {createPortal(<AnimatePresence>{open && <div className="drop-box" key="drop"><div className="drop-shade" onClick={() => setOpen(false)} />
      <motion.div ref={box} className="drop" role="dialog" aria-label={label} style={{ top: at.top, left: at.left, maxHeight: at.most, transformOrigin: '30px 0' }} initial={{ opacity: 0, scale: 0.94, y: -8 }} animate={{ opacity: 1, scale: 1, y: 0 }} exit={{ opacity: 0, scale: 0.97, y: -4, transition: { duration: 0.12 } }} transition={SPRING} onKeyDown={(event) => { if (event.key === 'Escape') setOpen(false) }}>{inside(() => setOpen(false))}</motion.div>
    </div>}</AnimatePresence>, document.body)}
  </>
}

/** With more than this, there is a way to find one. */
const MANY = 8
/** Every project, and what comes before and after them. One after the other they fall into place. */
function List({ projects, before, after, row, note }: { projects: Project[]; before?: ReactNode[]; after?: ReactNode; row: (project: Project) => ReactNode; note?: string }) {
  const [find, setFind] = useState('')
  const wanted = find.trim().toLowerCase(), shown = wanted ? projects.filter((each) => each.name.toLowerCase().includes(wanted)) : projects
  const all: [string, ReactNode][] = [...(wanted ? [] : before ?? []).map((each, i): [string, ReactNode] => [`b${i}`, each]), ...shown.map((each): [string, ReactNode] => [each.id, row(each)]), ...(after && !wanted ? [['after', after] as [string, ReactNode]] : [])]
  return <>
    {note && <p className="drop-note">{note}</p>}
    {projects.length > MANY && <label className="find drop-find"><Icon name="search" size={17} /><span className="sr">Find a project</span><input value={find} placeholder={`Find in ${projects.length} projects`} autoCapitalize="none" autoCorrect="off" onChange={(event) => setFind(event.target.value)} />{find && <button type="button" className="bare" aria-label="Clear" onClick={() => setFind('')}><Icon name="close" size={14} /></button>}</label>}
    <div className="rows">{all.map(([key, inside], i) => <motion.div key={key} initial={{ opacity: 0, y: -10 }} animate={{ opacity: 1, y: 0 }} transition={{ ...SPRING, delay: wanted ? 0 : Math.min(i, 9) * 0.022 }}>{inside}</motion.div>)}{!all.length && <Row title="Nothing is called that" />}</div>
  </>
}
/** What is chosen. A new choice comes in from below, and the one before goes up. */
const Name = ({ text }: { text: string }) => <span className="where-roll"><AnimatePresence mode="popLayout" initial={false}><motion.b key={text} initial={{ y: '80%', opacity: 0 }} animate={{ y: 0, opacity: 1 }} exit={{ y: '-80%', opacity: 0 }} transition={SPRING}>{text}</motion.b></AnimatePresence></span>

/** In which project a chat is, or in none. */
export function ProjectDrop({ project, onPick, title, fixed, stays }: { project: Id; onPick: (project: Id) => void; /** The chat it belongs to. */ title?: string; fixed?: string; /** Why it cannot be another one now. */ stays?: string }) {
  const server = useServer()
  const all = [...(server?.projects ?? [])].sort((a, b) => b.made - a.made)
  const now = all.find((each) => each.id === project), name = now?.name ?? 'No project'
  const inside = <span className="where-name">{title !== undefined && <b>{title}</b>}<span>{title === undefined ? <Name text={name} /> : <small>{name}{fixed}</small>}<Icon name="down" size={title === undefined ? 14 : 11} /></span></span>
  return <Drop className="where" label={`${title ? `${title}, ` : ''}project: ${now?.name ?? 'none'}`} inside={(close) => stays ? <><p className="drop-note">{stays}</p><div className="rows"><Row icon={now ? 'folder' : 'chat'} title={name} about={now ? <span className="one-line">{short(now.folder, `/home/${server!.about.user}`)}</span> : undefined} chosen onClick={close} /></div></> : <List projects={all}
    before={[<Row icon="chat" title="No project" about="Just talk. It gets a folder of its own" chosen={!project} onClick={() => { close(); onPick('') }} />]}
    row={(each) => <Row icon="folder" title={each.name} about={<span className="one-line">{short(each.folder, `/home/${server!.about.user}`)}</span>} chosen={each.id === project} onClick={() => { close(); onPick(each.id) }} />}
    after={<Row icon="plus" title="New project" end={<i />} onClick={() => { close(); go({ page: 'newproject' }) }} />} />}>{inside}</Drop>
}

/** Which chats are shown: all of them, those without a project, or those of one. */
export function ChatsDrop({ value, onPick }: { value: string; onPick: (value: string) => void }) {
  const server = useServer()!
  const of = (id: Id) => server.chats.filter((chat) => chat.project === id)
  const about = (chats: typeof server.chats) => { const every = (part: number) => (part === chats.length ? '' : `${part} `), asks = chats.filter((chat) => chat.mood === 'asking').length, works = chats.filter((chat) => chat.mood === 'working').length; return `${some(chats.length, 'chat')}${asks ? `, ${every(asks)}waiting for you` : works ? `, ${every(works)}at work` : ''}` }
  const end = (chats: typeof server.chats, chosen: boolean) => !chosen && chats.some((chat) => chat.mood === 'working') ? <Nine /> : undefined
  // The one that was talked in last is the first.
  const used = server.projects.map((project) => ({ project, at: Math.max(0, ...of(project.id).map((chat) => chat.at)) })).filter((each) => each.at > 0).sort((a, b) => b.at - a.at).map((each) => each.project)
  const free = of(''), name = value === 'all' ? 'All chats' : value === '' ? 'No project' : used.find((each) => each.id === value)?.name ?? 'All chats'
  return <Drop className="where" label={`Chats of: ${name}`} inside={(close) => <List projects={used}
    before={[<Row icon="history" title="All chats" about={about(server.chats)} chosen={value === 'all'} onClick={() => { close(); onPick('all') }} />, ...(free.length ? [<Row icon="chat" title="No project" about={about(free)} end={end(free, value === '')} chosen={value === ''} onClick={() => { close(); onPick('') }} />] : [])]}
    row={(each) => <Row icon="folder" title={each.name} about={about(of(each.id))} end={end(of(each.id), each.id === value)} chosen={each.id === value} onClick={() => { close(); onPick(each.id) }} />} />}><span className="where-name"><span><Name text={name} /><Icon name="down" size={15} /></span></span></Drop>
}
