/** Where the person writes, with everything that decides how it is answered right under it. */
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Icon, Mark, type IconName } from '../icons'
import { native } from '../native'
import { go } from '../nav'
import { ask, knows, say, useServer } from '../store'
import type { Given, Id, Mode, Skill } from '../types'
import { modelName, whoOf, type How } from '../who'
import { MODES, last, size, spoken } from '../words'
import { again, bring, drop, give, hand, heldIn, useHeld, type Held } from './give'
import { Picker } from './Picker'
import { Bare, Row, Sheet, Waits, type Deed } from './Ui'

export type Clip = { mime: string; data: string }
/** What was typed and not sent yet stays with its chat, also when the app was closed. */
const clips = new Map<string, Clip[]>()
const kept = (name: string) => localStorage.getItem(`draft:${name}`) ?? ''
export const keep = (name: string, text: string) => { if (text) localStorage.setItem(`draft:${name}`, text); else localStorage.removeItem(`draft:${name}`) }

/** Pictures from a camera are far larger than any model looks at. */
async function shrink(file: File): Promise<Clip | null> {
  try {
    const image = await createImageBitmap(file, { imageOrientation: 'from-image' })
    const scale = Math.min(1, 1568 / Math.max(image.width, image.height))
    const canvas = document.createElement('canvas')
    canvas.width = Math.round(image.width * scale); canvas.height = Math.round(image.height * scale)
    canvas.getContext('2d')!.drawImage(image, 0, 0, canvas.width, canvas.height)
    const mime = file.type === 'image/png' && canvas.width * canvas.height < 1_200_000 ? 'image/png' : 'image/jpeg'
    return { mime, data: canvas.toDataURL(mime, 0.86).split(',')[1] }
  } catch { return null }
}

interface Props { name: string; project: Id; chat?: Id; label: string; hint: string; big?: boolean; keys?: ReactNode; busy?: boolean; onStop?: () => void; onSend: (text: string, clips: Clip[], files: Given[]) => void; ready?: boolean; /** What else can be done with what was written. */ more?: (what: Written) => (Deed | false)[] }
export interface Written { some: boolean; /** Hands it over and leaves nothing here. It is null while a file is still on its way. */ take: () => { text: string; images: Clip[]; files: Given[] } | null; clear: () => void }
export function Compose({ name, project, chat, label, hint, big, keys, busy, onStop, onSend, ready = true, more }: Props) {
  const [text, setText] = useState(() => kept(name))
  const [mine, setMine] = useState<Clip[]>(clips.get(name) ?? [])
  const [at, setAt] = useState(0)
  const [open, setOpen] = useState(false)
  const field = useRef<HTMLTextAreaElement>(null)
  const [skills, setSkills] = useState(false)
  const [armed, setArmed] = useState(false)
  const pictures = useRef<HTMLInputElement>(null)
  const files = useRef<HTMLInputElement>(null)
  const server = useServer()
  const held = useHeld(name)
  const takes = knows(server, '1.2.0')
  useEffect(() => { const timer = setTimeout(() => keep(name, text), 250); return () => { clearTimeout(timer) } }, [name, text])
  useEffect(() => { clips.set(name, mine) }, [name, mine])
  useLayoutEffect(() => { const element = field.current!; element.style.height = '0'; element.style.height = `${Math.min(element.scrollHeight, innerHeight * 0.34)}px` }, [text])
  // Words from elsewhere, like a message that is written differently, or something shared with the app.
  useEffect(() => { const on = (event: Event) => { const { to, text, clips, files } = (event as CustomEvent).detail; if (to === name) { setText(text); if (clips?.length) setMine(clips); if (files?.length) bring(name, files); field.current?.focus() } }; addEventListener('words', on); return () => removeEventListener('words', on) }, [name])
  const some = !!text.trim() || mine.length > 0 || held.length > 0
  const under = held.some((each) => each.state === 'waits' || each.state === 'sends'), broken = held.some((each) => each.state === 'failed')
  const clear = () => { setText(''); setMine([]); keep(name, ''); clips.delete(name); for (const each of heldIn(name)) drop(name, each.id) }
  const take = () => { const what = { text: text.trim(), images: mine, files: hand(name) }; clear(); return what }
  const post = () => { native.buzz('tick'); setArmed(false); const what = take(); onSend(what.text, what.images, what.files) }
  const send = () => {
    if (!some || !ready) return
    if (broken) return say('One file did not get through. Try it again, or leave it out', true)
    // It goes by itself as soon as the last file is there. Pressed again, it waits.
    if (under) { native.buzz('tick'); return setArmed(!armed) }
    post()
  }
  useEffect(() => { if (!armed) return; if (broken || !some) setArmed(false); else if (!under && ready) post() }, [armed, under, broken, some, ready])
  const add = async (list: File[]) => {
    const all = await Promise.all(list.slice(0, 8).map(shrink))
    // What cannot be drawn here, like some pictures from an iPhone, still is a file that an agent can open.
    const odd = list.slice(0, 8).filter((_, i) => !all[i])
    if (odd.length && takes) give(name, odd); else if (odd.length) say('One of these is not a picture that can be read', true)
    setMine((now) => [...now, ...all.filter((each) => !!each)].slice(0, 8))
  }
  const chosen = (list: FileList) => { const all = [...list], drawn = all.filter((file) => file.type.startsWith('image/')), rest = all.filter((file) => !file.type.startsWith('image/')); if (drawn.length) void add(drawn); if (rest.length && takes) give(name, rest) }
  const put = (from: number, to: number, word: string) => { const next = `${text.slice(0, from)}${word} ${text.slice(to)}`; setText(next); const end = from + word.length + 1; setAt(end); requestAnimationFrame(() => { field.current?.focus(); field.current?.setSelectionRange(end, end) }) }
  return <>
    <Offers text={text} at={at} project={project} chat={chat} onPut={put} />
    <form className="compose" data-big={big} onSubmit={(event) => { event.preventDefault(); send() }}>
      {mine.length > 0 && <div className="clips">{mine.map((clip, i) => <button key={i} type="button" className="clip" aria-label={`Leave out picture ${i + 1}`} onClick={() => setMine(mine.filter((_, j) => j !== i))}><img src={`data:${clip.mime};base64,${clip.data}`} alt="" /><Icon name="close" size={18} /></button>)}</div>}
      {held.length > 0 && <ul className="held" aria-label="Files">{held.map((each) => <HeldFile key={each.id} file={each} onDrop={() => drop(name, each.id)} />)}</ul>}
      <textarea ref={field} rows={1} value={text} placeholder={hint} aria-label={label} maxLength={200_000} enterKeyHint="enter" onChange={(event) => { setText(event.target.value); setAt(event.target.selectionStart) }} onSelect={(event) => setAt(event.currentTarget.selectionStart)}
        onPaste={(event) => { if (event.clipboardData.files.length) { event.preventDefault(); chosen(event.clipboardData.files) } }}
        onKeyDown={(event) => { if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); send() } }} />
      <div className="compose-keys">
        <Bare icon="plus" label="Add something" onClick={() => setOpen(true)} />
        <input ref={pictures} type="file" accept="image/*" multiple hidden onChange={(event) => { void add([...event.target.files ?? []]); event.target.value = '' }} />
        <input ref={files} type="file" multiple hidden onChange={(event) => { give(name, [...event.target.files ?? []]); event.target.value = '' }} />
        {keys}
        <span className="compose-space" />
        {busy && !some ? <button type="button" className="send" aria-label="Stop" onClick={() => { native.buzz('no'); onStop?.() }}><Icon name="stop" size={18} /></button> : <button type="submit" className="send" aria-label={armed ? 'It goes when the files are there. Press to wait' : 'Send'} aria-busy={armed} disabled={!some || !ready}>{armed ? <i className="turn" /> : <Icon name="send" size={20} />}</button>}
      </div>
    </form>
    <Sheet open={open} onClose={() => setOpen(false)} title="Add">
      <div className="tiles">
        <Tile icon="file" name="Files" about={takes ? 'Any kind' : 'Update first'} onClick={() => { setOpen(false); if (takes) files.current?.click(); else { say('Update the server first'); go({ page: 'updates' }) } }} />
        <Tile icon="picture" name="Pictures" about="It sees them" onClick={() => { setOpen(false); pictures.current?.click() }} />
        <Tile icon="book" name="Skills" about="Pick one" onClick={() => { setOpen(false); setSkills(true) }} />
      </div>
      <div className="rows">{(more?.({ some, clear, take: () => (under || broken ? (say(broken ? 'One file did not get through. Try it again, or leave it out' : 'Wait until the files are on the server', true), null) : take()) }) ?? []).filter((each) => !!each).map((each) => <Row key={each.name} icon={each.icon} title={each.name} about={each.about} chosen={each.chosen} end={<i />} onClick={() => { setOpen(false); each.run() }} />)}</div>
    </Sheet>
    <Skills open={skills} onClose={() => setSkills(false)} project={project} now={text.match(/^\/([\w-]+)/)?.[1]} onPick={(skill) => { setSkills(false); const rest = text.replace(/^\/[\w-]+\s*/, ''); setText(`/${skill} ${rest}`); requestAnimationFrame(() => field.current?.focus()) }} />
  </>
}

const Tile = ({ icon, name, about, onClick }: { icon: IconName; name: string; about: string; onClick: () => void }) => <button type="button" className="tile" onClick={() => { native.buzz('tick'); onClick() }}><Icon name={icon} size={24} /><b>{name}</b><small>{about}</small></button>

/** One file on its way, or there. */
function HeldFile({ file, onDrop }: { file: Held; onDrop: () => void }) {
  const share = file.size ? file.at / file.size : file.state === 'there' ? 1 : 0
  const words = file.state === 'failed' ? file.why : file.state === 'there' ? size(file.size) : file.state === 'waits' ? `Waits, ${size(file.size)}` : `${Math.floor(share * 100)}% of ${size(file.size)}`
  return <li data-state={file.state}>
    {file.state === 'failed' ? <button type="button" className="held-again" aria-label={`Send ${file.name} again`} onClick={() => again(file.id)}><Icon name="reload" size={18} /></button> : <Icon name="file" size={20} />}
    <span><b>{file.name}</b><small role={file.state === 'failed' ? 'alert' : undefined}>{words}</small></span>
    <button type="button" className="held-out" aria-label={`Leave out ${file.name}`} onClick={onDrop}><Icon name="close" size={14} /></button>
    {file.state !== 'there' && file.state !== 'failed' && <i className="held-bar" role="progressbar" aria-label={file.name} aria-valuenow={Math.floor(share * 100)} aria-valuemin={0} aria-valuemax={100}><i style={{ transform: `scaleX(${share})` }} /></i>}
  </li>
}

/** Every skill that works here, and a way to write one. */
function Skills({ open, onClose, project, now, onPick }: { open: boolean; onClose: () => void; project: Id; now?: string; onPick: (name: string) => void }) {
  const [all, setAll] = useState<Skill[] | null>(null)
  const [bad, setBad] = useState('')
  useEffect(() => { if (!open) return; setBad(''); void ask<Skill[]>('skills', { project }).then(setAll, (why: Error) => setBad(why.message)) }, [open, project])
  const part = (title: string, list: { name: string; about: string }[]) => list.length > 0 && <section className="group"><h2>{title}</h2><div className="rows">{list.map((each) => <Row key={each.name} icon="book" title={spoken(each.name)} about={each.about} chosen={each.name === now} end={<i />} onClick={() => onPick(each.name)} />)}</div></section>
  return <Sheet open={open} onClose={onClose} title="Skills" tall={(all?.length ?? 0) > 5}>
    {bad ? <p className="soft">{bad}</p> : !all ? <Waits /> : <>
      {part('Of this project', all.filter((each) => each.project))}
      {part('Yours', all.filter((each) => !each.project))}
      {!all.length && <p className="soft" style={{ padding: '0 6px 14px' }}>A skill is a way to do something, written down once. Every agent can follow it.</p>}
      {part('Always there', OWN)}
      <div className="rows"><Row icon="plus" title="Write a new one" onClick={() => { onClose(); go({ page: 'skill' }) }} /></div>
    </>}
  </Sheet>
}

const OWN = [{ name: 'init', about: 'Look at the project and write down how it works' }, { name: 'review', about: 'Look over what was changed and find mistakes' }]
/** Files after an at, and skills after a slash. */
function Offers({ text, at, project, chat, onPut }: { text: string; at: number; project: Id; chat?: Id; onPut: (from: number, to: number, word: string) => void }) {
  const [files, setFiles] = useState<string[]>([])
  const [skills, setSkills] = useState<Skill[]>([])
  const before = text.slice(0, at)
  const file = before.match(/(?:^|\s)@([^\s@]*)$/)?.[1]
  const command = before.match(/^\/([\w-]*)$/)?.[1]
  useEffect(() => {
    if (file === undefined || !project) return setFiles([])
    let on = true
    const timer = setTimeout(() => void ask<string[]>('project.find', { project, chat, text: file }).then((found) => on && setFiles(found.slice(0, 12)), () => {}), 90)
    return () => { on = false; clearTimeout(timer) }
  }, [file, project, chat])
  const wants = command !== undefined
  useEffect(() => { if (wants) void ask<Skill[]>('skills', { project }).then(setSkills, () => {}) }, [wants, project])
  const commands = wants ? [...OWN, ...skills].filter((each) => each.name.startsWith(command!)) : []
  if (!(file !== undefined && files.length) && !commands.length) return null
  return <div className="offers" role="listbox" aria-label="Suggestions">
    {commands.map((each) => <button key={each.name} type="button" role="option" aria-selected={false} onClick={() => onPut(0, at, `/${each.name}`)}><Icon name="book" size={18} /><span><b>/{each.name}</b><small>{each.about}</small></span></button>)}
    {file !== undefined && files.map((path) => <button key={path} type="button" role="option" aria-selected={false} onClick={() => onPut(at - file.length - 1, at, `@${path}`)}><Icon name="file" size={18} /><span><b>{last(path)}</b><small>{path}</small></span></button>)}
  </div>
}

/** With which agent and model it works, and how freely. */
export function HowKeys({ now, onChange, onEffort, before, fresh }: { /** For a chat that has not begun. */ fresh?: boolean; now: How; onChange: (change: Partial<How>) => void; onEffort: (id: string, value: string) => void; before?: string }) {
  const server = useServer()
  const [open, setOpen] = useState<'model' | 'mode' | null>(null)
  if (!server) return null
  const who = whoOf(server, now.agent), model = modelName(server, now, before)
  const mode = MODES.find((each) => each.id === now.mode)!
  return <>
    <button type="button" className="pick" aria-haspopup="dialog" aria-label={`${who.name}, model: ${model}`} onClick={() => setOpen('model')}><Mark icon={who.icon} name={who.name} size={19} /><span>{model}</span><Icon name="down" size={11} /></button>
    <button type="button" className="pick" style={{ flexShrink: 0 }} aria-haspopup="dialog" aria-label={`How freely it works: ${mode.name}`} onClick={() => setOpen('mode')}><Icon name={mode.icon} size={18} /><span>{mode.name}</span></button>
    <Picker open={open === 'model'} onClose={() => setOpen(null)} now={now} onPick={onChange} onEffort={onEffort} />
    <ModeSheet open={open === 'mode'} onClose={() => setOpen(null)} now={now.mode} agent={now.agent} fresh={fresh} onPick={(mode) => { onChange({ mode }); setOpen(null) }} />
  </>
}
export function ModeSheet({ open, onClose, now, onPick, agent = '', fresh }: { fresh?: boolean; open: boolean; onClose: () => void; now: Mode; onPick: (mode: Mode) => void; agent?: string }) {
  const server = useServer()
  return <Sheet open={open} onClose={onClose} title="How freely it works"><div className="rows">{MODES.map((each) => <Row key={each.id} icon={each.icon} title={each.name} about={agent && each.id === 'auto' ? 'Changes files in its folder freely. Asks before a command that does more than look.' : each.about} chosen={each.id === now} onClick={() => onPick(each.id)} />)}</div>
    {agent ? <p className="soft">{whoOf(server, agent).name} is a program of its own and runs with the rights of your user. The sandbox is for Harnex's own agent only.</p> : server && !server.sandbox && <p className="soft">The kernel of this server is too old for the sandbox. In Auto, agents ask before every command.</p>}
    {fresh && <p className="soft">This counts for one chat. What every new one starts with is in the settings, under Freedom and limits.</p>}</Sheet>
}
