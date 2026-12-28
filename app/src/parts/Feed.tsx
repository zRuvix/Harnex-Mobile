/** One conversation: what was said, what was done, and what waits for a yes. */
import { memo, useEffect, useMemo, useState } from 'react'
import { Icon, type IconName } from '../icons'
import { native } from '../native'
import { go } from '../nav'
import { ask, act, say } from '../store'
import type { Answer, Chat, FileChange, Id, Item, Tool } from '../types'
import { last, lasted, size, some } from '../words'
import { Nine } from './Nine'
import { Area, Key, Sheet, useHold } from './Ui'
import { Copy, Diff, Words } from './Words'

const ICONS: Record<string, IconName> = { read: 'file', list: 'folder', grep: 'search', glob: 'search', search: 'globe', web_search: 'globe', fetch: 'globe', web_fetch: 'globe', edit: 'pen', write: 'pen', patch: 'pen', apply_patch: 'pen', run: 'terminal', bash: 'terminal', check: 'check', app: 'play', start: 'play', browser: 'globe', browse: 'globe', helper: 'team', task: 'team', plan: 'tasks', skill: 'book', remember: 'bulb', memory: 'bulb', view: 'eye', mcp: 'plug' }
const iconOf = (tool: Tool): IconName => ICONS[tool.name] ?? (tool.name.includes('__') ? 'plug' : 'bolt')

/** Pictures come from the server once, and stay for as long as the app is open. */
const blobs = new Map<string, string>()
export function Shot({ name, whole }: { name: string; whole?: boolean }) {
  const [src, setSrc] = useState(blobs.get(name))
  const [open, setOpen] = useState(false)
  useEffect(() => {
    if (src) return
    let on = true
    void ask<string>('blob', { id: name }).then((data) => { const text = `data:image/${name.endsWith('.png') ? 'png' : name.endsWith('.webp') ? 'webp' : name.endsWith('.gif') ? 'gif' : 'jpeg'};base64,${data}`; blobs.set(name, text); if (on) setSrc(text) }, () => {})
    return () => { on = false }
  }, [name, src])
  return <><button type="button" className="shot" style={whole ? { width: '100%', height: 'auto', minHeight: 120 } : undefined} aria-label="Look at the picture" onClick={() => src && setOpen(true)}>{src && <img src={src} alt="" />}</button>{src && <Viewer src={src} open={open} onClose={() => setOpen(false)} />}</>
}
export function Viewer({ src, open, onClose }: { src: string; open: boolean; onClose: () => void }) {
  return <Sheet open={open} onClose={onClose} title="Picture" tall><img src={src} alt="" style={{ display: 'block', width: '100%', borderRadius: 14 }} /></Sheet>
}

// What it did ------------------------------------------------------------------------------

const plusMinus = (changes: FileChange[]) => { const added = changes.reduce((sum, each) => sum + each.added, 0), removed = changes.reduce((sum, each) => sum + each.removed, 0); return <>{added > 0 && <i className="plus">+{added}</i>} {removed > 0 && <i className="less">-{removed}</i>}</> }

const Deed = memo(function Deed({ chat, id, tool }: { chat: Id; id: Id; tool: Tool }) {
  const [open, setOpen] = useState(false)
  const [whole, setWhole] = useState<Tool | null>(null)
  const live = tool.state === 'running'
  const shown = live ? tool : whole ?? tool
  const inside = !!(tool.detail || tool.output || tool.changes?.length || tool.images?.length || tool.preview)
  return <div className="deed" data-state={tool.state}>
    <button type="button" className="deed-key" aria-expanded={inside ? open : undefined} disabled={!inside} onClick={() => setOpen(!open)}>{live ? <Nine /> : <Icon name={tool.state === 'failed' ? 'alert' : tool.state === 'denied' ? 'close' : tool.state === 'stopped' ? 'stop' : iconOf(tool)} size={17} />}<code>{tool.title}</code><small>{tool.changes?.length ? plusMinus(tool.changes) : tool.ms > 1500 ? lasted(tool.ms) : ''}</small></button>
    {open && <div className="deed-in in-new">
      {shown.detail && <div className="deed-part"><header><span>{tool.name === 'run' ? 'Command' : 'Asked for'}</span><Copy text={shown.detail} /></header><pre className="out">{shown.detail}</pre></div>}
      {shown.changes?.map((change) => <div key={change.path} className="deed-part"><header><span>{change.path}</span><small style={{ padding: 12 }}>{plusMinus([change])}</small></header><Diff lines={change.lines} /></div>)}
      {shown.output && <div className="deed-part"><header><span>What came back</span><Copy text={shown.output} /></header><pre className="out">{shown.output}</pre></div>}
      {tool.cut && !whole && !live && <Key onClick={() => void act<Item>('chat.item', { id: chat, item: id }).then((item) => item?.kind === 'tool' && setWhole(item))}>Show all of it</Key>}
      {shown.images?.map((name) => <Shot key={name} name={name} whole />)}
      {tool.preview && <Key icon="globe" onClick={() => native.preview(tool.preview!.port, tool.preview!.path, tool.title)}>Open port {tool.preview.port}</Key>}
    </div>}
  </div>
})

/** In a few words what all of these were. */
function summary(tools: Tool[]) {
  const sum = new Map<string, number>()
  for (const tool of tools) { const kind = tool.changes?.length ? 'changed' : ['read', 'list', 'grep', 'glob', 'view'].includes(tool.name) ? 'looked' : tool.name === 'run' ? 'ran' : tool.name === 'check' ? 'checked' : ['search', 'fetch', 'web_search', 'web_fetch'].includes(tool.name) ? 'web' : tool.name === 'remember' ? 'noted' : tool.name === 'preview' ? 'shown' : 'other'; sum.set(kind, (sum.get(kind) ?? 0) + 1) }
  const files = new Set(tools.flatMap((tool) => tool.changes?.map((change) => change.path) ?? [])).size
  const noted = sum.get('noted')
  const parts = [files && `changed ${some(files, 'file')}`, sum.get('ran') && `ran ${some(sum.get('ran')!, 'command')}`, sum.get('looked') && `looked at ${some(sum.get('looked')!, 'thing')}`, sum.get('web') && `asked the web ${sum.get('web') === 1 ? 'once' : `${sum.get('web')} times`}`, sum.get('checked') && 'ran your check', noted && 'noted something for later', sum.get('other') && `did ${some(sum.get('other')!, 'other thing')}`].filter(Boolean) as string[]
  const text = parts.slice(0, 3).join(', ')
  return text ? text[0].toUpperCase() + text.slice(1) : 'Worked'
}

type Thought = Item & { kind: 'thinking' }
type Done = Item & Tool
function Did({ chat, items, live }: { chat: Id; items: (Done | Thought)[]; live: boolean }) {
  const [open, setOpen] = useState(false)
  const tools = items.filter((item): item is Done => item.kind === 'tool')
  const changes = useMemo(() => { const all = new Map<string, FileChange>(); for (const tool of tools) if (tool.state === 'done') for (const change of tool.changes ?? []) { const old = all.get(change.path); all.set(change.path, old ? { ...change, added: old.added + change.added, removed: old.removed + change.removed, lines: [...old.lines, ...change.lines] } : change) } return [...all.values()] }, [items])
  const [look, setLook] = useState<FileChange | null>(null)
  const previews = tools.filter((tool) => tool.preview && tool.state === 'done').filter((tool, i, all) => all.findIndex((each) => each.preview!.port === tool.preview!.port && each.preview!.path === tool.preview!.path) === i)
  const failed = tools.filter((tool) => tool.state === 'failed').length
  // While it works the last few are shown. Once it is through, they fold into one line.
  const shown = open || items.length === 1 ? items : live ? items.slice(-3) : []
  return <>
    <div className="did">
      {items.length > 1 && (!live || items.length > 3) && <button type="button" className="did-key" aria-expanded={open} onClick={() => setOpen(!open)}><span>{live && !open ? `${items.length - 3} earlier steps` : `${summary(tools)}${failed ? `, ${failed} failed` : ''}`}</span><Icon name="right" size={11} /></button>}
      {shown.map((item) => item.kind === 'tool' ? <Deed key={item.id} chat={chat} id={item.id} tool={item} /> : <Thinks key={item.id} item={item} live={live && item === items.at(-1)} />)}
    </div>
    {!live && changes.length > 0 && <div className="helpers">{changes.map((change) => <button key={change.path} type="button" className="edit" onClick={() => setLook(change)}><Icon name="file" size={18} /><span>{last(change.path)}</span><small>{plusMinus([change])}</small></button>)}</div>}
    {previews.map((tool) => <Key key={tool.id} wide kind="main" icon="globe" onClick={() => native.preview(tool.preview!.port, tool.preview!.path, tool.title)}>{tool.detail && tool.detail.length < 40 ? `Open ${tool.detail}` : `Open port ${tool.preview!.port}`}</Key>)}
    <Sheet open={!!look} onClose={() => setLook(null)} title={look ? last(look.path) : ''} tall>{look && <><p className="soft select">{look.path}</p><div className="deed-part"><Diff lines={look.lines} most={3000} /></div></>}</Sheet>
  </>
}
function Thinks({ item, live }: { item: Thought; live: boolean }) {
  const [open, setOpen] = useState(false)
  return <div className="deed"><button type="button" className="deed-key" aria-expanded={open} disabled={!item.text} onClick={() => setOpen(!open)}><Icon name="bulb" size={17} /><code style={{ fontFamily: 'inherit', fontSize: 14.5 }}>{live ? 'Thinking' : item.ms > 1000 ? `Thought for ${lasted(item.ms)}` : 'Thought'}</code></button>{open && <div className="deed-in in-new"><div className="soft"><Words text={item.text} /></div></div>}</div>
}

// What waits for the person ---------------------------------------------------------------

const answer = async (chat: Id, name: string, answer: Answer) => { native.buzz(answer.say === 'no' ? 'no' : 'yes'); try { await ask('chat.answer', { id: chat, ask: name, answer }); return true } catch (why) { say((why as Error).message, true); return false } }

function Wants({ chat, tool, project }: { chat: Id; tool: Tool; project: boolean }) {
  const asks = tool.asks!
  const [busy, setBusy] = useState('')
  const [no, setNo] = useState<string | null>(null)
  const go = (says: Answer) => { setBusy(says.say); void answer(chat, asks.id, says).then((good) => { if (!good) setBusy('') }) }
  return <section className="ask in-new" role="group" aria-label="It asks for a yes">
    <b>{tool.changes?.length ? `Change ${last(tool.changes[0].path)}?` : tool.name === 'run' ? 'Run this command?' : tool.title}</b>
    {tool.changes?.length ? tool.changes.map((change) => <Diff key={change.path} lines={change.lines} />) : tool.detail && <pre>{tool.detail}</pre>}
    <p>{asks.why}</p>
    {no !== null ? <><Area name="What should it do instead?" hideName placeholder="Say what it should do instead, or leave this empty" rows={2} value={no} onChange={setNo} autoFocus /><div className="keys-two keys"><Key wide onClick={() => setNo(null)}>Back</Key><Key wide kind="main" busy={busy === 'no'} onClick={() => go({ say: 'no', text: no.trim() })}>{no.trim() ? 'Send' : 'Just no'}</Key></div></>
      : <><div className="keys-two keys"><Key wide disabled={!!busy} onClick={() => setNo('')}>No</Key><Key wide kind={asks.grave ? 'warn' : 'main'} busy={busy === 'yes'} disabled={!!busy} onClick={() => go({ say: 'yes' })}>Yes, once</Key></div>
        {asks.always && <><Key wide busy={busy === 'always'} disabled={!!busy} onClick={() => go({ say: 'always' })}>Always in this {project ? 'project' : 'chat'}</Key><small className="ask-always">Always means everything that starts with <code className="code">{asks.always}</code></small></>}</>}
  </section>
}

type Asked = Item & { kind: 'question' }
function Question({ chat, item }: { chat: Id; item: Asked }) {
  const [chosen, setChosen] = useState<string[]>([])
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  if (item.answer !== undefined) return <div className="answered"><small>{item.text}</small><p>{item.answer}</p></div>
  const send = (words: string) => { if (!words) return; setBusy(true); void answer(chat, item.ask, { say: 'text', text: words }).then((good) => { if (!good) setBusy(false) }) }
  const pick = (option: string) => item.several ? setChosen((now) => (now.includes(option) ? now.filter((each) => each !== option) : [...now, option])) : send(option)
  return <section className="ask in-new" role="group" aria-label="It has a question">
    <b>{item.text}</b>
    {item.options.length > 0 && <div className="options">{item.options.map((option) => <button key={option} type="button" className="option" role={item.several ? 'checkbox' : undefined} aria-checked={item.several ? chosen.includes(option) : undefined} disabled={busy} onClick={() => pick(option)}><span style={{ flex: 1 }}>{option}</span>{chosen.includes(option) && <Icon name="check" size={17} />}</button>)}</div>}
    <Area name="Your own answer" hideName placeholder={item.options.length ? 'Or write your own answer' : 'Your answer'} rows={1} value={text} onChange={setText} />
    {(item.several || !item.options.length || !!text.trim()) && <Key wide kind="main" busy={busy} disabled={!text.trim() && !chosen.length} onClick={() => send([...chosen, text.trim()].filter(Boolean).join('\n'))}>Answer</Key>}
  </section>
}

// Putting it together -------------------------------------------------------------------------

type Shown = { key: string } & ({ kind: 'one'; item: Item } | { kind: 'did'; items: (Done | Thought)[] } | { kind: 'helpers'; items: Done[] })
function group(items: Item[]): Shown[] {
  const all: Shown[] = []
  for (const item of items) {
    // The plan has a place of its own above, and a question is asked below.
    if (item.kind === 'tool' && (item.name === 'plan' || item.name === 'ask')) continue
    const last = all.at(-1)
    if (item.kind === 'tool' && item.state !== 'asking') {
      if (item.helper) { if (last?.kind === 'helpers') last.items.push(item); else all.push({ key: item.id, kind: 'helpers', items: [item] }) }
      else if (last?.kind === 'did') last.items.push(item)
      else all.push({ key: item.id, kind: 'did', items: [item] })
    } else if (item.kind === 'thinking') { if (last?.kind === 'did') last.items.push(item); else all.push({ key: item.id, kind: 'did', items: [item] }) }
    else all.push({ key: item.id, kind: 'one', item })
  }
  return all
}

/** `under` shows only what one helper did. */
export const Feed = memo(function Feed({ chat, items, under, onMine }: { chat: Chat; items: Item[]; under?: Id; onMine?: (item: Item & { kind: 'user' }) => void }) {
  const asking = items.filter((item) => item.kind === 'tool' && item.state === 'asking' && item.under)
  const groups = useMemo(() => group(items.filter((item) => item.under === under)), [items, under])
  return <>
    {groups.map((each, i) => {
      if (each.kind === 'did') return <Did key={each.key} chat={chat.id} items={each.items} live={i === groups.length - 1 && chat.mood === 'working'} />
      if (each.kind === 'helpers') return <div key={each.key} className="helpers">{each.items.map((item) => <button key={item.id} type="button" className="helper" onClick={() => go({ page: 'helper', id: chat.id, item: item.id })}>{item.state === 'running' ? <Nine /> : <Icon name={item.state === 'done' ? 'check' : 'alert'} size={16} />}<span className="agent-in"><b>{item.title}</b><small>{item.state === 'running' ? item.helper!.now || 'Starting' : `${some(item.helper!.steps, 'step')}, ${lasted(item.ms)}`}</small></span><Icon name="right" size={13} /></button>)}</div>
      const { item } = each
      switch (item.kind) {
        case 'user': return <Mine key={item.id} item={item} idle={chat.mood !== 'working' && chat.mood !== 'asking'} onMore={onMine && (() => onMine(item))} />
        case 'text': return <div key={item.id}><Words text={item.text} /></div>
        case 'tool': return <Wants key={item.id} chat={chat.id} project={!!chat.project} tool={item} />
        case 'question': return <Question key={item.id} chat={chat.id} item={item} />
        case 'note': return <p key={item.id} className="feed-note select" data-bad={item.bad}>{item.text}</p>
        default: return null
      }
    })}
    {!under && asking.map((item) => <Wants key={item.id} chat={chat.id} project={!!chat.project} tool={item as Done} />)}
  </>
})

function Mine({ item, idle, onMore }: { item: Item & { kind: 'user' }; idle: boolean; onMore?: () => void }) {
  const hold = useHold(onMore)
  return <div className="mine select" data-waits={item.waits} data-command={item.text.startsWith('/')} {...hold}>{!!item.images?.length && <div className="mine-pictures">{item.images.map((name) => <Shot key={name} name={name} />)}</div>}{!!item.files?.length && <div className="mine-files">{item.files.map((file) => <button key={file.path} type="button" onClick={() => go({ page: 'file', path: file.path })}><Icon name="file" size={18} /><span><b>{file.name}</b><small>{size(file.size)}</small></span></button>)}</div>}{item.text}{item.waits && <p className="mine-note">{idle ? 'It reads this when you go on' : 'It reads this at its next step'}</p>}{onMore && <button type="button" className="sr" onClick={onMore}>More for this message</button>}</div>
}
