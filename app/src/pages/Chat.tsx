/** Talking to an agent. A new chat and one that goes on are the same page. */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { back, became, go, show } from '../nav'
import { Compose, HowKeys, type Clip, type Written } from '../parts/Compose'
import { ProjectDrop } from '../parts/Drop'
import { Feed } from '../parts/Feed'
import { Nine } from '../parts/Nine'
import { Picker } from '../parts/Picker'
import { Bare, Deeds, Key, None, Page, sure, Waits } from '../parts/Ui'
import { Behind, ChatRow, runAgent } from '../parts/Work'
import { act, ask, catchUp, get, isOld, look, Lost, older, once, say, tell, unsay, useChat, useProject, useServer, useTalk, useUnsent } from '../store'
import type { Chat, Given, Id, Item } from '../types'
import { agentOf, hasModel, here, keepHow, lastHow, modelName, useKept, whoOf, works, type How } from '../who'
import { at, count, lasted, money, some } from '../words'
import { watchView } from './Browser'
import { write } from './Later'

/** Stays at the end while something is added there, unless the person scrolled away from it. */
function useEnd(deps: unknown[]) {
  const box = useRef<HTMLDivElement>(null)
  const [far, setFar] = useState(false)
  const sticks = useRef(true)
  const onScroll = useCallback(() => { const element = box.current!; const left = element.scrollHeight - element.scrollTop - element.clientHeight; sticks.current = left < 90; setFar(left > 400) }, [])
  useLayoutEffect(() => { const element = box.current; if (element && sticks.current) element.scrollTop = element.scrollHeight }, deps)
  useEffect(() => { const element = box.current; if (!element) return; const watch = new ResizeObserver(() => { if (sticks.current) element.scrollTop = element.scrollHeight }); watch.observe(element); return () => watch.disconnect() }, [])
  const toEnd = () => { sticks.current = true; box.current?.scrollTo({ top: box.current.scrollHeight, behavior: 'smooth' }) }
  return { box, far, onScroll, toEnd, sticks }
}

export function Works({ since, now }: { since: number; now: string }) {
  const [, tick] = useState(0)
  useEffect(() => { const timer = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(timer) }, [])
  return <div className="at-it" role="status"><Nine /><span>{now || 'Working'}</span><small>{since > 0 && lasted(Date.now() - since)}</small></div>
}

export default function ChatPage({ id, project, tab }: { id?: Id; project?: Id; /** It is one of the five places and not a page on top. */ tab?: boolean }) {
  return id ? <Talk key={id} id={id} /> : <New key={project ?? ''} project={project} tab={tab} />
}

// Before the first word --------------------------------------------------------------------------

let last: { text: string; once: string } | null = null
function New({ project: given, tab }: { project?: Id; tab?: boolean }) {
  const server = useServer()!
  const start = given ?? localStorage.getItem('project') ?? ''
  const [picked, setProject] = useState(start)
  const project = server.projects.some((each) => each.id === picked) ? picked : ''
  const [mode, setMode] = useState<How['mode'] | null>(null)
  useKept()
  const how: How = { ...lastHow(server), ...mode && { mode } }
  const [copy, setCopy] = useState(false)
  const [busy, setBusy] = useState(false)
  const name = tab ? 'new' : `new:${project}`
  const now = server.projects.find((each) => each.id === project)
  const change = ({ mode, ...more }: Partial<How>) => { if (mode) setMode(mode); if (Object.keys(more).length) keepHow(server, { ...how, ...more }) }
  const place = (id: Id) => { setProject(id); setCopy(false); if (tab) localStorage.setItem('project', id) }
  const who = whoOf(server, how.agent), agent = agentOf(server, how.agent)
  const some1 = hasModel(server) || server.agents.some(here)
  const ready = how.agent ? !!agent && works(agent) : hasModel(server)
  const send = async (text: string, images: Clip[], files: Given[]) => {
    setBusy(true)
    // The same words again after the line broke are the same chat, not a second one.
    if (last?.text !== text) last = { text, once: once() }
    try { const chat = await ask<Chat>('chat.new', { project, text, images, files, copy: copy && !!project, once: last.once, ...how }); last = null; setMode(null); setCopy(false); became(chat.id) } catch (why) {
      say(why instanceof Lost ? 'There is no connection. Your words are still here' : (why as Error).message, true)
      dispatchEvent(new CustomEvent('words', { detail: { to: name, text, clips: images, files } }))
    }
    // The first page stays where it is behind the chat, ready for the next one.
    setBusy(false)
  }
  const going = server.chats.filter((chat) => chat.mood === 'asking' || chat.mood === 'working' || chat.mood === 'limited' || chat.fresh && !chat.archived).sort((a, b) => Number(b.mood === 'asking') - Number(a.mood === 'asking') || b.at - a.at)
  const later = (kind: 'queue' | 'schedule') => (what: Written) => { const has = what.take(); if (!has) return; write({ from: name, project, ...has, copy: copy && !!project, ...how }); setMode(null); setCopy(false); go({ page: 'task', kind }) }
  return <div className="page">
    <header className="bar talk-bar" data-tab={tab}>
      {!tab && <Bare icon="back" label="Back" onClick={() => back()} />}
      <ProjectDrop project={project} onPick={place} />
      <span style={{ flex: 1 }} />
      {tab && <Bare icon="gear" label="Settings" onClick={() => go({ page: 'settings' })} />}
    </header>
    <div className="scroll home">
      {tab && <Behind />}
      {tab && going.length > 0 && <section className="group"><h2>What is new</h2><div className="rows">{going.slice(0, 2).map((chat) => <ChatRow key={chat.id} chat={chat} />)}</div>{going.length > 2 && <button type="button" className="did-key" style={{ padding: '0 6px' }} onClick={() => show('chats')}><span>{going.length - 2} more in Chats</span><Icon name="right" size={11} /></button>}</section>}
      {some1 ? <div className="hello"><Mark icon={who.icon} name={who.name} size={56} /><h1>{now ? `What should be done in ${now.name}?` : `Talk to ${who.name}`}</h1><p>{ready ? now ? `${who.name} works in its folder on your server, also while your phone is off.` : 'No project needed. Choose one above when it should work on something.' : agent?.state === 'sign_in' ? `${who.name} is not signed in yet.` : agent?.why || 'It does not work right now.'}</p>{!ready && agent && <Key kind="main" onClick={() => go({ page: 'agent', id: agent.id })}>{agent.state === 'sign_in' ? 'Sign in' : 'Look at it'}</Key>}</div>
        : <div className="hello"><Mark icon="harnex" name="Harnex" size={60} /><h1>Who should work for you?</h1><p>Get an agent you know, like Claude Code or Codex, and sign in with your plan. Or give Harnex an endpoint of your own.</p><div className="keys" style={{ justifyContent: 'center' }}><Key kind="main" onClick={() => go({ page: isOld(server) ? 'updates' : 'agents' })}>Choose an agent</Key><Key onClick={() => go({ page: 'endpoint' })}>Add an endpoint</Key></div></div>}
    </div>
    <div className="foot"><div className="foot-in">
      {copy && !!project && <button type="button" className="tag" aria-label="Do not work in a copy" onClick={() => setCopy(false)}><Icon name="copy" size={15} />In a copy of the project<Icon name="close" size={12} /></button>}
      <Compose name={name} project={project} label="What should be done" hint={now ? `Ask ${who.name} to build or fix something` : `Message ${who.name}`} ready={ready && !busy} onSend={(text, images, files) => void send(text, images, files)}
        more={(what) => [
          (!!project || what.some) && { icon: 'chat', name: 'New chat', about: project ? 'With no project' : 'Leaves out what is written here', run: () => { if (tab || !project) what.clear(); place('') } },
          !!project && { icon: 'copy', name: 'Work in a copy', about: 'On a branch of its own, so several agents do not get in each other\'s way', chosen: copy, run: () => setCopy(!copy) },
          !isOld(server) && { icon: 'tasks', name: 'Put it in the queue', about: 'It starts when the ones before it are done', run: () => later('queue')(what) },
          !isOld(server) && { icon: 'calendar', name: 'Do it at a set time', about: 'Once, or again and again', run: () => later('schedule')(what) },
        ]}
        keys={<HowKeys now={how} fresh onChange={change} onEffort={(id, value) => change(id ? { options: { ...how.options, [id]: value } } : { effort: value as How['effort'] })} />} />
    </div></div>
  </div>
}

// The conversation --------------------------------------------------------------------------------

export const howOf = (chat: Chat): How => ({ agent: chat.agent ?? '', options: chat.options ?? {}, pick: chat.pick, mode: chat.mode, effort: chat.effort })
const atWork = (chat?: Chat) => chat?.mood === 'working' || chat?.mood === 'asking'
/** Other choices for a chat that goes on. Another agent hears what was said so far. */
export async function changeHow(chat: Chat, change: Partial<How>): Promise<boolean> {
  const { id } = chat, server = get().server
  const other = change.agent !== undefined && change.agent !== (chat.agent ?? '')
  if (other && server && atWork(get().server?.chats.find((each) => each.id === id))) {
    const now = whoOf(server, chat.agent ?? '').name, next = whoOf(server, change.agent!).name
    if (!await sure({ title: `Stop ${now} and go on with ${next}?`, text: `${now} is at work. What it did so far stays, and ${next} hears what was said.`, yes: 'Stop and switch' })) return false
    if (await act('chat.stop', { id }) === undefined) return false
    for (let i = 0; i < 60 && atWork(get().server?.chats.find((each) => each.id === id)); i++) await new Promise((done) => setTimeout(done, 100))
  }
  if (change.mode && await act('chat.set', { id, mode: change.mode }) === undefined) return false
  if (change.pick && await act('chat.set', { id, pick: change.pick }) === undefined) return false
  if (other) { if (await act('chat.hand', { id, agent: change.agent, options: change.options ?? {} }, 120_000) === undefined) return false }
  else if (change.options && chat.agent && await act('chat.hand', { id, options: change.options }) === undefined) return false
  if (change.agent === undefined || !server) return true
  const how = { ...howOf(chat), ...change }
  keepHow(server, how)
  // An answer that is being written is finished with what it began with.
  if (!other && atWork(get().server?.chats.find((each) => each.id === id))) say(`${modelName(server, how)} gives the next answer`)
  return true
}
export const changeEffort = (chat: Chat, id: string, value: string) => void (id ? act('chat.hand', { id: chat.id, options: { [id]: value } }) : act('chat.set', { id: chat.id, effort: value }))

function Talk({ id }: { id: Id }) {
  const server = useServer()
  const chat = useChat(id)
  const talk = useTalk(id)
  const project = useProject(chat?.project ?? '')
  const unsent = useUnsent(id)
  const [more, setMore] = useState(false)
  const [picking, setPicking] = useState(false)
  const [mine, setMine] = useState<(Item & { kind: 'user' }) | null>(null)
  const { box, far, onScroll, toEnd, sticks } = useEnd([talk?.items, unsent, chat?.mood])
  useEffect(() => { void catchUp(id); return look(`chat:${id}`) }, [id])
  const fresh = chat?.fresh
  useEffect(() => { if (fresh) void act('chat.seen', { id }) }, [id, fresh])
  if (!chat) return <Page title="Chat"><None icon="chat" title="This chat is gone" /></Page>
  const busy = atWork(chat)
  const load = async () => { const element = box.current!; const from = element.scrollHeight - element.scrollTop; await older(id); requestAnimationFrame(() => { element.scrollTop = element.scrollHeight - from }) }
  const helping = talk?.items.some((item) => item.kind === 'tool' && item.state === 'running')
  const who = whoOf(server, chat.agent ?? '')
  const view = server?.views.find((each) => each.chat === id)
  const move = async (to: Id) => { if (to === chat.project) return; if (await act('chat.hand', { id, project: to }, 120_000) !== undefined) say(to ? `It goes on in ${server?.projects.find((each) => each.id === to)?.name}` : 'It goes on without a project') }
  return (
    <div className="page">
      <header className="bar talk-bar">
        <Bare icon="back" label="Back" onClick={() => back()} />
        <ProjectDrop project={chat.project} title={chat.title || 'New chat'} fixed={`${chat.copy ? ', in a copy' : ''}${chat.cost > 0 ? `, ${money(chat.cost)}` : ''}`} onPick={(to) => void move(to)}
          stays={chat.copy ? 'This chat works in a copy of its project, so it stays there.' : busy ? `${who.name} is at work. When it is done, you can move the chat to another project.` : undefined} />
        <Bare icon="eye" label="What was changed" onClick={() => go({ page: 'changes', project: chat.project, chat: id })} />
        <Bare icon="more" label="More for this chat" onClick={() => setMore(true)} />
      </header>
      {chat.plan.length > 0 && <Plan chat={chat} />}
      <div className="chat">
        <div className="feed" ref={box} onScroll={onScroll} aria-label="Conversation" role="log">
          <div className="feed-in">
            {!talk?.loaded ? <Waits label="Loading the conversation" /> : <>
              {talk.more && <button type="button" className="did-key" style={{ alignSelf: 'center' }} onClick={() => void load()}>Show what was before</button>}
              {!talk.items.length && !unsent.length && <None icon="chat" title="Nothing said yet">Say what should be done. {project ? `It can read, write and run things in ${project.name}.` : 'It has a folder of its own on your server.'}</None>}
              <Feed chat={chat} items={toldOnce(talk.items, chat.mood === 'limited' && !!chat.resume_at)} onMine={setMine} />
              {unsent.map((each) => <div key={each.once} className="mine" data-waits={!each.failed}>{each.text || (each.files?.length ? some(each.files.length, 'file') : some(each.images.length, 'picture'))}<p className="mine-note">{each.failed ? <button type="button" onClick={() => { unsay(id, each.once); dispatchEvent(new CustomEvent('words', { detail: { to: id, text: each.text, clips: each.images, files: each.files } })) }}>Not sent: {each.failed}. Press to write it again</button> : 'Waits for the connection'}</p></div>)}
              {chat.mood === 'working' && !helping && <Works since={chat.since} now={chat.helpers ? `${some(chat.helpers, 'helper')} at work` : `${who.name} works`} />}
              {chat.mood === 'limited' && <section className="limit in-new"><b>{who.name} has reached its limit</b><p>{chat.resume_at ? `It goes on by itself ${at(chat.resume_at)}, also when your phone is off. You can go on with another agent now, and it hears what was said.` : 'Try it later, or go on with another agent. It hears what was said.'}</p><div className="keys"><Key kind="main" icon="swap" onClick={() => setPicking(true)}>Switch agent</Key><Key onClick={() => void act('chat.again', { id })}>Try now</Key>{!!chat.resume_at && <Key onClick={() => void act('chat.stop', { id })}>Do not go on</Key>}</div></section>}
              {chat.mood === 'failed' && talk.items.at(-1)?.kind === 'note' && <div className="keys"><Key icon="reload" onClick={() => void act('chat.again', { id })}>Try again</Key><Key icon="swap" onClick={() => setPicking(true)}>Switch agent</Key></div>}
            </>}
          </div>
        </div>
        {far && <button type="button" className="down" aria-label="To the end" onClick={toEnd}><Icon name="down" size={18} /></button>}
      </div>
      <div className="foot"><div className="foot-in">
        {view && busy && <button type="button" className="tag" onClick={() => watchView(view.id)}><Icon name="globe" size={16} />It uses the browser. Watch it<Icon name="right" size={11} /></button>}
        <Compose name={id} project={chat.project} chat={id} busy={busy} onStop={() => void act('chat.stop', { id })} label={`To ${who.name}`} hint={busy ? 'Say more. It reads it next' : `Message ${who.name}`} onSend={(text, images, files) => { sticks.current = true; tell(id, text, images, files) }}
          more={() => [
            { icon: 'chat', name: 'New chat', about: project ? `In ${project.name}` : 'With no project', run: () => go({ page: 'chat', project: chat.project }) },
            !!project && { icon: 'folder', name: 'New chat with no project', about: 'Just to talk or ask', run: () => go({ page: 'chat', project: '' }) },
          ]}
          keys={<HowKeys now={howOf(chat)} before={chat.model} onChange={(change) => void changeHow(chat, change)} onEffort={(name, value) => changeEffort(chat, name, value)} />} />
      </div></div>
      <Picker open={picking} onClose={() => setPicking(false)} title="Who goes on" now={howOf(chat)} onPick={(change) => void changeHow(chat, change).then((done) => done && act('chat.again', { id }))} />
      <ChatDeeds chat={chat} open={more} onClose={() => setMore(false)} inside />
      <Deeds open={!!mine} onClose={() => setMine(null)} title="Your message" all={mine ? [
        { icon: 'copy', name: 'Copy', run: () => native.copy(mine.text) },
        !!mine.before && { icon: 'undo', name: 'Go back to before this', about: 'Files and conversation, so you can say it differently', danger: true, run: () => void goBack(id, mine, true, true) },
        { icon: 'pen', name: 'Take only the conversation back', about: 'The files stay as they are now', run: () => void goBack(id, mine, false, true) },
        !!mine.before && { icon: 'reset', name: 'Take only the files back', about: 'The agent still knows what was said', run: () => void goBack(id, mine, true, false) },
      ] : []} />
    </div>
  )
}

async function goBack(id: Id, item: Item & { kind: 'user' }, files: boolean, talk: boolean) {
  if (files && !(await sure({ title: 'Take the files back?', text: 'Every file of the project is put back to how it was before this message, also what you changed yourself since then.', yes: 'Take back', danger: true }))) return
  const done = await act<{ text: string; files: string[] }>('chat.back', { id, item: item.id, files, talk })
  if (!done) return
  if (talk) dispatchEvent(new CustomEvent('words', { detail: { to: id, text: done.text } }))
  say(files ? `${some(done.files.length, 'file')} put back` : 'The conversation is back there')
}

function Plan({ chat }: { chat: Chat }) {
  const [open, setOpen] = useState(false)
  const done = chat.plan.filter((step) => step.state === 'done').length
  const now = chat.plan.find((step) => step.state === 'now') ?? chat.plan.find((step) => step.state === 'open')
  return <section className="plan" aria-label="Plan"><button type="button" className="plan-key" aria-expanded={open} onClick={() => setOpen(!open)}><Icon name="tasks" size={18} /><span>{now ? now.text : 'All of the plan is done'}</span><small>{done} of {chat.plan.length}</small></button>
    {open && <ol className="in-new">{chat.plan.map((step, i) => <li key={i} data-state={step.state}><i>{step.state === 'done' ? <Icon name="check" size={14} /> : step.state === 'now' && chat.mood === 'working' ? <Nine /> : <i />}</i><span>{step.text}<span className="sr">{step.state === 'done' ? ', done' : step.state === 'now' ? ', now' : ''}</span></span></li>)}</ol>}</section>
}

/** Everything that can be done with a chat, from inside it and from the list. */
/** An agent that cannot go on often says why in its answer too, and the card below says it best. */
function toldOnce(items: Item[], carded: boolean) {
  const last = items.at(-1), before = items.at(-2)
  if (last?.kind !== 'note' || !last.bad) return items
  const twice = before?.kind === 'text' && !!before.text.trim() && last.text.includes(before.text.trim())
  return twice || carded ? [...items.slice(0, twice ? -2 : -1), ...carded ? [] : [last]] : items
}

export function ChatDeeds({ chat, open, onClose, inside }: { chat: Chat; open: boolean; onClose: () => void; inside?: boolean }) {
  const server = useServer()
  const [model, setModel] = useState(false)
  const { id } = chat
  const who = whoOf(server, chat.agent ?? ''), agent = agentOf(server, chat.agent ?? '')
  const busy = atWork(chat)
  const full = chat.fits ? Math.min(100, Math.round((chat.filled / chat.fits) * 100)) : 0
  return <>
    <Deeds open={open} onClose={onClose} title={chat.title || 'Chat'} all={[
      busy && { icon: 'stop', name: 'Stop', about: 'It keeps what it did so far', run: () => void act('chat.stop', { id }) },
      !inside && { icon: 'eye', name: 'What was changed', run: () => go({ page: 'changes', project: chat.project, chat: id }) },
      !!chat.copy && { icon: 'check', name: 'Bring its work into the project', about: 'It worked in a copy so far', run: () => void sure({ title: 'Bring its work over?', text: 'What it changed in its copy is put into the project itself. You can still undo it there, under Changes.', yes: 'Bring over' }).then(async (yes) => { if (yes) { const files = await act<string[]>('chat.bring', { id }); if (files) say(files.length ? `${some(files.length, 'file')} brought over` : 'There was nothing to bring over') } }) },
      { icon: 'pen', name: 'Rename', run: () => void sure({ title: 'Rename this chat', field: { name: 'Name', value: chat.title }, yes: 'Rename' }).then((yes) => yes && void act('chat.set', { id, title: yes.text })) },
      !inside && { icon: 'swap', name: 'Agent and model', about: `${who.name} now. Another one hears what was said so far`, run: () => setModel(true) },
      !!agent && { icon: 'terminal', name: `Open ${agent.name} itself`, about: agent.resumes ? 'This conversation, in its own program' : 'In its own program, in the same folder', run: () => void runAgent(agent.id, 'open', { chat: id }) },
      inside && !chat.project && { icon: 'folder', name: 'Its files', about: 'What it made in its own folder', run: () => go({ page: 'folder', path: `~/.harnex/data/copies/${id}` }) },
      inside && !busy && !chat.agent && { icon: 'memory', name: 'Make room in its memory', about: `${full}% full, ${count(chat.filled)} of ${count(chat.fits)}. It sums up what was said`, run: () => void act('chat.compact', { id }, 300_000).then((done) => done !== undefined && say('It was summed up')) },
      { icon: 'archive', name: chat.archived ? 'Put it back on the list' : 'Put away', about: chat.archived ? undefined : 'Gone from the list, kept on the server', run: () => { void act('chat.set', { id, archived: !chat.archived }); if (inside && !chat.archived) back() } },
      { icon: 'trash', name: 'Delete', danger: true, run: () => void sure({ title: 'Delete this chat?', text: chat.copy ? 'The conversation and its copy of the project are deleted. What was not brought over is lost.' : 'The conversation is deleted. What it changed in the project stays.', yes: 'Delete', danger: true }).then(async (yes) => { if (yes) { if (inside) back(); await act('chat.delete', { id }) } }) },
    ]} />
    <Picker open={model} onClose={() => setModel(false)} title="Agent and model" now={howOf(chat)} onPick={(change) => void changeHow(chat, change)} onEffort={(name, value) => changeEffort(chat, name, value)} />
  </>
}

/** What one helper did, by itself. */
export function HelperPage({ id, item }: { id: Id; item: Id }) {
  const chat = useChat(id)
  const talk = useTalk(id)
  const { box, onScroll } = useEnd([talk?.items])
  const helper = talk?.items.find((each) => each.id === item)
  if (!chat || helper?.kind !== 'tool') return <Page title="Helper"><None icon="team" title="This helper is gone" /></Page>
  return <Page title={helper.title} about={`${helper.state === 'running' ? 'At work' : 'Finished'}, ${some(helper.helper?.steps ?? 0, 'step')}`} flat><div className="chat"><div className="feed" ref={box} onScroll={onScroll}><div className="feed-in">
    {helper.detail && <div className="mine select">{helper.detail}</div>}
    <Feed chat={chat} items={talk!.items} under={item} />
    {helper.output && <div className="answered"><small>What it reported</small><p className="select" style={{ whiteSpace: 'pre-wrap' }}>{helper.output}</p></div>}
    {helper.state === 'running' && <Works since={helper.at} now={helper.helper?.now ?? ''} />}
  </div></div></div></Page>
}
