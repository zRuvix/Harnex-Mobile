/** Work that starts without the person: one after the other, or by the clock. */
import { useState } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { go, here, instead } from '../nav'
import { ModeSheet, type Clip } from '../parts/Compose'
import { Picker } from '../parts/Picker'
import { Area, Bare, Deeds, Field, Group, Key, None, Page, Row, Segments, sure, Toggle, useEdits } from '../parts/Ui'
import { Choose } from '../parts/Work'
import { act, knows, saveConfig, useServer } from '../store'
import type { Every, Given, Job, NewChat, Schedule } from '../types'
import { lastHow, modelName, whoOf, type How } from '../who'
import { ago, at, DAYS, MODES, size, some } from '../words'

type Draft = How & { /** The chat it was written in. */ from?: string; project: string; text: string; copy: boolean; images?: Clip[]; files?: Given[] }
let draft: Draft | null = null
/** What was written in a new chat and is meant for later. */
export const write = (what: Draft) => { draft = what }

const clock = (minute: number) => new Date(2020, 0, 1, Math.floor(minute / 60), minute % 60).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
export function often(every: Every) {
  if (every.how === 'once') return `Once, ${at(every.at)}`
  if (every.how === 'hours') return every.hours === 1 ? 'Every hour' : every.hours === 24 ? 'Every 24 hours' : `Every ${every.hours} hours`
  const days = [...every.days].sort()
  return `${days.length === 7 ? 'Every day' : days.join() === '0,1,2,3,4' ? 'Monday to Friday' : days.join() === '5,6' ? 'At the weekend' : days.map((day) => DAYS[day]).join(', ')} at ${clock(every.minute)}`
}

function JobRow({ job, first, lastOne, onMove, onMore }: { job: Job; first?: boolean; lastOne?: boolean; onMove?: (by: number) => void; onMore: () => void }) {
  const server = useServer()!
  const who = whoOf(server, job.new.agent ?? server.config.agent ?? ''), project = server.projects.find((each) => each.id === job.new.project)
  return <div className="row"><button type="button" className="row-main" onClick={() => (job.chat ? go({ page: 'chat', id: job.chat }) : onMore())}><span className="row-icon"><Mark icon={who.icon} name={who.name} size={22} /></span><span className="row-in"><b className="two-lines">{job.new.title || job.new.text}</b><small data-bad={job.state === 'failed'}>{[job.state === 'failed' ? 'It did not work' : job.state === 'done' ? 'Done' : job.state === 'running' ? 'At work' : '', project?.name ?? 'No project'].filter(Boolean).join(', ')}</small></span></button>
    {onMove && <><Bare icon="up" size={18} label="Earlier" disabled={first} onClick={() => onMove(-1)} /><Bare icon="down" size={18} label="Later" disabled={lastOne} onClick={() => onMove(1)} /></>}<Bare icon="more" size={18} label="More for this task" onClick={onMore} /></div>
}

export function QueuePage() {
  const server = useServer()!
  const { queue, config } = server
  const [picked, setPicked] = useState<Job | null>(null)
  const waiting = queue.jobs.filter((job) => job.state === 'waiting'), running = queue.jobs.filter((job) => job.state === 'running'), over = queue.jobs.filter((job) => job.state === 'done' || job.state === 'failed').reverse()
  const move = (from: number, by: number) => { native.buzz('tick'); const ids = waiting.map((job) => job.id), [id] = ids.splice(from, 1); ids.splice(from + by, 0, id); void act('queue.order', { ids }) }
  const add = () => { draft = null; go({ page: 'task', kind: 'queue' }) }
  return <Page title="Queue" about={queue.paused ? 'Paused' : waiting.length ? `${some(waiting.length, 'task')} waiting` : 'Nothing waits'} keys={<Bare icon="plus" label="Add a task" onClick={add} />}>
    {!queue.jobs.length ? <None icon="tasks" title="Nothing in the queue" keys={<Key kind="main" icon="plus" onClick={add}>Add a task</Key>}>Write down several tasks, and your server does them one after the other, also while you sleep.</None> : <>
      <Group><Toggle icon="pause" title="Pause" about="What is at work goes on. Nothing new starts" on={queue.paused} onChange={(paused) => void act('queue.pause', { paused })} /></Group>
      {running.length > 0 && <Group title="At work">{running.map((job) => <JobRow key={job.id} job={job} onMore={() => setPicked(job)} />)}</Group>}
      {waiting.length > 0 && <Group title="Next">{waiting.map((job, i) => <JobRow key={job.id} job={job} first={i === 0} lastOne={i === waiting.length - 1} onMove={(by) => move(i, by)} onMore={() => setPicked(job)} />)}</Group>}
      {over.length > 0 && <Group title={over.some((job) => job.state === 'failed') ? 'Over' : 'Done before'}>{over.map((job) => <JobRow key={job.id} job={job} onMore={() => setPicked(job)} />)}</Group>}
    </>}
    <section className="group"><h2>How many at the same time</h2><Segments label="How many at the same time" value={`${config.at_once || 1}`} onChange={(many) => void saveConfig({ at_once: Number(many) })} all={['1', '2', '3', '4'].map((id) => ({ id, name: id }))} /><p className="about">More are faster, and need more memory. Two in the same project may get in each other's way, unless they work in copies.</p></section>
    <Deeds open={!!picked} onClose={() => setPicked(null)} title={picked?.new.text.slice(0, 60) ?? ''} all={picked ? [
      !!picked.chat && { icon: 'chat', name: 'Open its chat', run: () => go({ page: 'chat', id: picked.chat }) },
      picked.state === 'waiting' && { icon: 'pen', name: 'Change it', run: () => go({ page: 'task', kind: 'queue', id: picked.id }) },
      picked.state === 'failed' && { icon: 'reload', name: 'Do it again', run: () => void act('queue.add', picked.new) },
      picked.state !== 'running' && { icon: 'trash', name: 'Take it out', danger: true, run: () => void act('queue.remove', { id: picked.id }) },
    ] : []} />
  </Page>
}

export function SchedulesPage() {
  const server = useServer()!
  const [picked, setPicked] = useState<Schedule | null>(null)
  const add = () => { draft = null; go({ page: 'task', kind: 'schedule' }) }
  const all = [...server.schedules].sort((a, b) => Number(b.on) - Number(a.on) || (a.next || Infinity) - (b.next || Infinity))
  return <Page title="Scheduled tasks" about="Your server starts these by itself" keys={<Bare icon="plus" label="Add one" onClick={add} />}>
    {!all.length ? <None icon="calendar" title="Nothing scheduled" keys={<Key kind="main" icon="plus" onClick={add}>Schedule a task</Key>}>An agent can look for broken tests every morning, update packages at night, or do one thing at a set time.</None>
      : <div className="rows">{all.map((each) => { const who = whoOf(server, each.new.agent ?? server.config.agent ?? ''); return <div key={each.id} className="row"><button type="button" className="row-main" onClick={() => setPicked(each)}><span className="row-icon"><Mark icon={who.icon} name={who.name} size={22} /></span><span className="row-in"><b className="two-lines">{each.name || each.new.text}</b><small>{often(each.every)}</small>{each.why ? <small data-bad="true">{each.why}</small> : each.on && each.next > 0 && each.every.how !== 'once' ? <small>Next {at(each.next)}</small> : !each.on && each.last > 0 && <small>Last {ago(each.last)} ago</small>}</span></button>
        <button type="button" className="switch-key" role="switch" aria-checked={each.on} aria-label={`Turn ${each.name || 'it'} on`} onClick={() => { native.buzz('tick'); void act('schedule.set', { ...each, on: !each.on, zone: -new Date().getTimezoneOffset() }) }}><i className="switch" data-on={each.on}><i /></i></button></div> })}</div>}
    <Deeds open={!!picked} onClose={() => setPicked(null)} title={picked?.name || picked?.new.text.slice(0, 60) || ''} all={picked ? [
      { icon: 'play', name: 'Do it now', about: 'Besides its usual times', run: () => void act('schedule.run', { id: picked.id }) },
      !!picked.chat && { icon: 'chat', name: 'Open its last chat', run: () => go({ page: 'chat', id: picked.chat }) },
      { icon: 'pen', name: 'Change it', run: () => go({ page: 'task', kind: 'schedule', id: picked.id }) },
      { icon: 'trash', name: 'Delete', danger: true, run: () => void sure({ title: 'Delete this?', text: 'It does not start any more. The chats it made stay.', yes: 'Delete', danger: true }).then((yes) => yes && void act('schedule.remove', { id: picked.id })) },
    ] : []} />
  </Page>
}

/** Enough to see that something is different. Pictures only count, they are large. */
const told = ([now, ...rest]: [Draft, string, Every]) => JSON.stringify([{ ...now, images: now.images?.length ?? 0 }, ...rest])
const two = (n: number) => `${n}`.padStart(2, '0')
const local = (time: number) => { const date = new Date(time); return { day: `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`, minute: date.getHours() * 60 + date.getMinutes() } }
/** One task for the queue or the clock: what, by whom, where, and when. */
export function TaskPage({ kind, id }: { kind: 'queue' | 'schedule'; id?: string }) {
  const server = useServer()!
  const old = kind === 'queue' ? server.queue.jobs.find((job) => job.id === id) : undefined, plan = kind === 'schedule' ? server.schedules.find((each) => each.id === id) : undefined
  const [start] = useState<Draft>(() => { const saved = old?.new ?? plan?.new, usual = lastHow(server); const mine = saved ? { agent: saved.agent ?? server.config.agent ?? '', options: saved.options ?? {}, pick: saved.pick ?? usual.pick, mode: saved.mode ?? usual.mode, effort: saved.effort ?? usual.effort, project: saved.project, text: saved.text, copy: saved.copy, images: saved.images, files: saved.files } : draft ?? { ...usual, project: localStorage.getItem('project') ?? '', text: '', copy: false }; draft = null; return { ...mine, project: server.projects.some((each) => each.id === mine.project) ? mine.project : '' } })
  const [now, setNow] = useState(start)
  const [name, setName] = useState(plan?.name ?? '')
  const [how, setHow] = useState<Every['how']>(plan?.every.how ?? 'days')
  const [days, setDays] = useState(plan?.every.how === 'days' ? plan.every.days : [0, 1, 2, 3, 4])
  const [hours, setHours] = useState(plan?.every.how === 'hours' ? `${plan.every.hours}` : '6')
  const soon = local(plan?.every.how === 'once' ? plan.every.at : Date.now() + 3_600_000)
  const [day, setDay] = useState(soon.day)
  const [minute, setMinute] = useState(plan?.every.how === 'days' ? plan.every.minute : plan?.every.how === 'once' ? soon.minute : 540)
  const [same, setSame] = useState(plan?.same ?? false)
  const [open, setOpen] = useState<'who' | 'mode' | 'where' | null>(null)
  const [busy, setBusy] = useState(false)
  const change = (more: Partial<Draft>) => setNow((old) => ({ ...old, ...more }))
  const who = whoOf(server, now.agent), mode = MODES.find((each) => each.id === now.mode)!, project = server.projects.find((each) => each.id === now.project)
  const every: Every = how === 'once' ? { how, at: new Date(`${day}T${two(Math.floor(minute / 60))}:${two(minute % 60)}`).getTime() } : how === 'hours' ? { how, hours: Math.min(720, Math.max(1, Number(hours) || 1)) } : { how, days, minute }
  const [first] = useState(() => told([now, name, every]))
  const good = !!now.text.trim() && (kind === 'queue' || (how === 'days' ? days.length > 0 : how === 'once' ? every.how === 'once' && every.at > Date.now() : Number(hours) > 0))
  // What was written in a chat goes back there when nothing comes of it here.
  const { from } = start
  const leave = useEdits(!busy && (from ? true : told([now, name, every]) !== first), from ? () => dispatchEvent(new CustomEvent('words', { detail: { to: from, text: now.text, clips: now.images, files: now.files } })) : undefined)
  const save = async () => {
    setBusy(true)
    const task: NewChat = { project: now.project, agent: now.agent, options: now.options, title: '', text: now.text.trim(), images: now.images ?? [], files: now.files ?? [], pick: now.pick, mode: now.mode, effort: now.effort, copy: now.copy && !!now.project }
    // Changed, it keeps its place among those that wait.
    const done = kind === 'queue' ? old && knows(server, '1.3.0') ? await act('queue.change', { id: old.id, new: task }) : await act('queue.add', task) : await act('schedule.set', { id: id ?? '', name: name.trim(), on: true, new: task, every, same, zone: -new Date().getTimezoneOffset(), last: plan?.last ?? 0, chat: plan?.chat ?? '' })
    if (done !== undefined && old && !knows(server, '1.3.0')) await act('queue.remove', { id: old.id })
    setBusy(false)
    if (done === undefined) return
    native.buzz('yes')
    // Coming from the list, back is the list. From a chat, it takes the place of this page.
    const list = kind === 'queue' ? 'queue' : 'schedules'
    if (here().stack.at(-2)?.page === list) leave(); else instead({ page: list })
  }
  return <Page title={id ? 'Change it' : kind === 'queue' ? 'For the queue' : 'Scheduled tasks'} foot={<Key wide kind="main" busy={busy} disabled={!good} onClick={() => void save()}>{id ? 'Save' : kind === 'queue' ? 'Put it in the queue' : 'Schedule it'}</Key>}>
    <div className="stack" style={{ marginBottom: 24 }}><Area name="What should be done" rows={5} value={now.text} onChange={(text) => change({ text })} placeholder={kind === 'queue' ? 'Add a dark mode to the settings page' : 'Run the tests. If something fails, find out why and fix it'} autoFocus={!now.text} />{kind === 'schedule' && <Field name="Name" value={name} onChange={setName} placeholder="Morning check" />}
      {(!!now.images?.length || !!now.files?.length) && <ul className="held held-all" aria-label="What goes with it">
        {now.images?.map((image, i) => <li key={`p${i}`} data-state="there"><img src={`data:${image.mime};base64,${image.data}`} alt="" /><span><b>Picture {i + 1}</b></span><button type="button" className="held-out" aria-label={`Leave out picture ${i + 1}`} onClick={() => change({ images: now.images!.filter((_, j) => j !== i) })}><Icon name="close" size={14} /></button></li>)}
        {now.files?.map((file) => <li key={file.id} data-state="there"><Icon name="file" size={20} /><span><b>{file.name}</b><small>{size(file.size)}</small></span><button type="button" className="held-out" aria-label={`Leave out ${file.name}`} onClick={() => change({ files: now.files!.filter((each) => each.id !== file.id) })}><Icon name="close" size={14} /></button></li>)}
      </ul>}</div>
    {kind === 'schedule' && <section className="group"><h2>When</h2><div className="stack" style={{ gap: 10 }}>
      <Segments label="How often" value={how} onChange={setHow} all={[{ id: 'days', name: 'On days' }, { id: 'hours', name: 'Every few hours' }, { id: 'once', name: 'Once' }]} />
      {how === 'days' && <div className="days">{DAYS.map((name, i) => <button key={name} type="button" aria-pressed={days.includes(i)} onClick={() => { native.buzz('tick'); setDays(days.includes(i) ? days.filter((each) => each !== i) : [...days, i].sort()) }}>{name}</button>)}</div>}
      {how === 'once' && <Field name="Day" type="date" value={day} min={local(Date.now()).day} onChange={setDay} />}
      {how !== 'hours' ? <Field name="Time" type="time" value={`${two(Math.floor(minute / 60))}:${two(minute % 60)}`} onChange={(value) => { const [hour, rest] = value.split(':').map(Number); if (!Number.isNaN(hour + rest)) setMinute(hour * 60 + rest) }} bad={how === 'once' && every.how === 'once' && every.at <= Date.now() ? 'That is over already' : undefined} about="Your time, also when you travel." /> : <Field name="Hours between" inputMode="numeric" value={hours} onChange={(value) => setHours(value.replace(/\D/g, '').slice(0, 3))} />}
    </div></section>}
    <Group title="How"><Row icon="folder" title={project?.name ?? 'No project'} about="Project" onClick={() => setOpen('where')} /><Row mark={<Mark icon={who.icon} name={who.name} size={22} />} title={modelName(server, now)} about={who.name} onClick={() => setOpen('who')} /><Row icon={mode.icon} title={mode.name} about={now.mode === 'ask' ? 'It waits for your answer in the middle, so your phone tells you' : mode.about} onClick={() => setOpen('mode')} />
      {!!project && <Toggle icon="copy" title="Work in a copy" about="You bring it over when you like it" on={now.copy} onChange={(copy) => change({ copy })} />}{kind === 'schedule' && how !== 'once' && <Toggle icon="chat" title="Always in the same chat" about="It then knows what it did the last time" on={same} onChange={setSame} />}</Group>
    <Picker open={open === 'who'} onClose={() => setOpen(null)} title="Who does it" now={now} onPick={change} onEffort={(id, value) => change(id ? { options: { ...now.options, [id]: value } } : { effort: value as How['effort'] })} />
    <ModeSheet open={open === 'mode'} onClose={() => setOpen(null)} agent={now.agent} now={now.mode} onPick={(mode) => { change({ mode }); setOpen(null) }} />
    <Choose open={open === 'where'} onClose={() => setOpen(null)} title="Project" now={now.project} all={[{ id: '', name: 'No project' }, ...server.projects.map((each) => ({ id: each.id, name: each.name }))]} onPick={(project) => change({ project })} />
  </Page>
}
