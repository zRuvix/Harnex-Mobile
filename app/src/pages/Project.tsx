import { useCallback, useEffect, useState } from 'react'
import { Icon } from '../icons'
import { native } from '../native'
import { back, go } from '../nav'
import { Area, Bare, Deeds, Field, Group, Key, None, Page, Row, Segments, Sheet, sure, Toggle, Waits } from '../parts/Ui'
import { Diff } from '../parts/Words'
import { act, ask, say, useChat, useProject, useServer } from '../store'
import type { Changed, GitView, Id, Project, Skill } from '../types'
import { ago, folderOf, last, short, some, spoken, when } from '../words'
import { ChatList } from './Chats'
import { Browser } from './Files'

type Part = 'agents' | 'files' | 'changes' | 'git' | 'apps' | 'rules'
const seen = new Map<Id, Part>()
export default function ProjectPage({ id, part: first }: { id: Id; part?: string }) {
  const server = useServer()!
  const project = useProject(id)
  const [part, setPart] = useState<Part>((first as Part) ?? seen.get(id) ?? 'agents')
  const [more, setMore] = useState(false)
  if (!project) return <Page title="Project"><None icon="folder" title="This project is gone" /></Page>
  const chats = server.chats.filter((chat) => chat.project === id)
  const runs = server.apps.filter((app) => app.project === id && app.running).length
  return <Page title={project.name} about={short(project.folder, `/home/${server.about.user}`)} flat keys={<><Bare icon="plus" label="New chat here" onClick={() => go({ page: 'chat', project: id })} /><Bare icon="more" label="More for this project" onClick={() => setMore(true)} /></>}>
    <div className="part-tabs"><Segments label="Parts of the project" value={part} onChange={(next) => { seen.set(id, next); setPart(next) }} all={[{ id: 'agents', name: 'Chats' }, { id: 'files', name: 'Files' }, { id: 'changes', name: 'Changes' }, { id: 'git', name: 'Git' }, { id: 'apps', name: 'Running', count: runs }, { id: 'rules', name: 'Rules' }]} /></div>
    {part === 'agents' && <div className="scroll">{chats.length ? <ChatList chats={chats} where={false} /> : <None icon="chat" title="No chat here yet" keys={<Key kind="main" icon="plus" onClick={() => go({ page: 'chat', project: id })}>New chat</Key>}>Say what you want built or fixed in {project.name}.</None>}</div>}
    {part === 'files' && <Browser root={project.folder} project={id} />}
    {part === 'changes' && <Changes project={id} />}
    {part === 'git' && <GitPart project={project} />}
    {part === 'apps' && <Running project={id} />}
    {part === 'rules' && <Rules key={id} project={project} />}
    <Deeds open={more} onClose={() => setMore(false)} title={project.name} all={[
      { icon: 'terminal', name: 'Terminal here', run: () => go({ page: 'terminal', folder: project.folder }) },
      { icon: 'pen', name: 'Rename', about: 'Its folder keeps its name', run: () => void sure({ title: 'Rename this project', field: { name: 'Name', value: project.name }, yes: 'Rename' }).then((yes) => yes && void act('project.set', { ...project, name: yes.text })) },
      { icon: 'copy', name: 'Copy its path', run: () => { native.copy(project.folder); say('Copied') } },
      { icon: 'trash', name: 'Remove', danger: true, run: () => void sure({ title: `Remove ${project.name}?`, text: 'Its chats are deleted. The folder stays on your server, unless you say otherwise.', check: { name: 'Delete the folder too', about: project.folder }, yes: 'Remove', danger: true }).then(async (yes) => { if (yes) { back(); await act('project.remove', { id, files: yes.checked }) } }) },
    ]} />
  </Page>
}

// Changes ----------------------------------------------------------------------------------

export function ChangesPage({ project, chat }: { project: Id; chat: Id }) {
  const about = useChat(chat)
  const name = useProject(project)?.name
  return <Page title="Changes" about={about?.copy ? `In the copy of ${about.title}` : name ?? 'In the folder of this chat'} flat><Changes project={project} chat={about?.copy || !project ? chat : undefined} /></Page>
}
const where = (how: string, path: string) => (path.includes('/') ? `${how}, in ${folderOf(path).replace(/^\//, '')}` : how)
const HOW = { new: 'New', gone: 'Deleted', changed: 'Changed' }
function Changes({ project, chat }: { project: Id; chat?: Id }) {
  const [files, setFiles] = useState<Changed[] | null>(null)
  const [open, setOpen] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const chats = useServer()!.chats
  const works = chats.filter((each) => each.project === project && each.mood === 'working').length
  const load = useCallback(() => ask<Changed[]>('changes', { project, chat }).then(setFiles, (why: Error) => { setFiles([]); say(why.message, true) }), [project, chat])
  useEffect(() => { void load() }, [load, works])
  const decide = async (keep: boolean, names: string[] | null) => { setBusy(true); const done = await act(keep ? 'changes.keep' : 'changes.undo', { project, chat, names }); if (done !== undefined) { native.buzz('yes'); await load() } setBusy(false) }
  const undo = async (names: string[], what: string) => { if (await sure({ title: `Undo ${what}?`, text: 'The files go back to how they were when you last kept them.', yes: 'Undo', danger: true })) await decide(false, names) }
  if (!files) return <Waits label="Looking at what was changed" />
  if (!files.length) return <None icon="check" title="Nothing to look at">What agents change shows up here. You can keep it or undo it, file by file or piece by piece.</None>
  return <div className="part"><div className="scroll">
    {works > 0 && <p className="about" style={{ padding: '0 6px 10px' }}>{some(works, 'agent')} still at work here. More may come.</p>}
    {files.map((file) => { const added = file.parts.flatMap((part) => part.lines).filter((line) => line[0] === '+').length, removed = file.parts.flatMap((part) => part.lines).filter((line) => line[0] === '-').length; return <section key={file.path} className="file-group">
      <Row icon="file" title={last(file.path)} about={where(HOW[file.how], file.path)} end={<span className="row-end">{added > 0 && <i className="plus">+{added}</i>} {removed > 0 && <i className="less">-{removed}</i>}</span>} onClick={() => setOpen(open === file.path ? null : file.path)} />
      {open === file.path && <div className="in-new">
        {file.binary && <p className="about" style={{ padding: '0 16px 12px' }}>This is not a text, so there is nothing to show.</p>}
        {file.parts.map((part) => <div key={part.id} className="piece"><header><span>Line {part.at}{part.about && `, ${part.about}`}</span>{file.parts.length > 1 && file.how === 'changed' && <button type="button" disabled={busy} onClick={() => void undo([part.id], 'this piece')}>Undo</button>}</header><Diff lines={part.lines} /></div>)}
        <div className="keys keys-two" style={{ padding: '0 8px 10px' }}><Key wide disabled={busy} onClick={() => void undo([file.path], last(file.path))}>Undo file</Key><Key wide disabled={busy} onClick={() => void decide(true, [file.path])}>Keep file</Key></div>
      </div>}
    </section> })}
  </div><footer className="page-foot"><div className="keys keys-two"><Key wide disabled={busy} onClick={() => void undo(files.map((file) => file.path), `all ${some(files.length, 'file')}`)}>Undo all</Key><Key wide kind="main" busy={busy} onClick={() => void decide(true, null)}>Keep all</Key></div></footer></div>
}

// Git -------------------------------------------------------------------------------------------

const STATE: Record<string, string> = { new: 'New', changed: 'Changed', deleted: 'Deleted', renamed: 'Renamed', conflict: 'Two versions clash' }
function GitPart({ project }: { project: Project }) {
  const server = useServer()!
  const [view, setView] = useState<GitView | null>(null)
  const [message, setMessage] = useState('')
  const [left, setLeft] = useState<string[]>([])
  const [busy, setBusy] = useState('')
  const [branches, setBranches] = useState(false)
  const [open, setOpen] = useState(false)
  const at = { project: project.id }
  const load = useCallback(() => ask<GitView>('git', at).then(setView, (why: Error) => say(why.message, true)), [project.id])
  useEffect(() => { void load() }, [load])
  const run = async (what: string, more: object, done: string) => { setBusy(what); const good = await act(what, { ...at, ...more }, 620_000); if (good !== undefined) { native.buzz('yes'); if (done) say(done) } await load(); setBusy(''); return good }
  if (!view) return <Waits />
  const { status } = view
  if (!status.there) return <None icon="branch" title="No Git here yet" keys={<Key kind="main" busy={!!busy} onClick={() => void run('git.init', {}, 'Git keeps track from now on')}>Start with Git</Key>}>Git remembers every version and sends your work to GitHub.</None>
  // It may be sent somewhere else than to GitHub.
  const hub = !status.remote || /github\.com/.test(status.remote) ? 'GitHub' : status.remote.replace(/^(\w+:\/\/)?([^@/]*@)?/, '').split(/[/:]/)[0]
  const chosen = status.files.filter((file) => !left.includes(file.path))
  const commit = async () => { if (await run('git.commit', { message, paths: chosen.length === status.files.length ? null : chosen.map((file) => file.path) }, 'Committed') !== undefined) { setMessage(''); setLeft([]) } }
  return <div className="scroll">
    <Group><Row icon="branch" title={status.branch} about={[status.ahead && `${some(status.ahead, 'commit')} to push`, status.behind && `${status.behind} to pull`].filter(Boolean).join(', ') || (status.upstream ? `Same as on ${hub}` : 'Only on this server')} onClick={() => setBranches(true)} />
      {status.remote && <Row icon="github" title={status.remote.replace(/^https?:\/\/(github\.com\/)?|\.git$/g, '')} about="Where it is sent to" />}</Group>
    <div className="keys keys-two" style={{ marginBottom: 24 }}>{status.remote ? <><Key wide icon="download" busy={busy === 'git.pull'} disabled={!!busy || !status.upstream} onClick={() => void run('git.pull', {}, 'You have the newest version')}>Pull</Key><Key wide icon="upload" kind={status.ahead || !status.upstream ? 'main' : undefined} busy={busy === 'git.push'} disabled={!!busy || !view.log.length} onClick={() => void run('git.push', {}, `It is on ${hub} now`)}>Push</Key></>
      : <Key wide icon="github" busy={busy === 'github.publish'} disabled={!!busy || !view.log.length} onClick={() => server.secrets.github ? void sure({ title: 'Put it on GitHub', text: 'A new private repository is made in your account. Only you can see it.', field: { name: 'Name', value: last(project.folder), code: true }, yes: 'Put it there' }).then((yes) => yes && void run('github.publish', { name: yes.text }, 'It is on GitHub now')) : go({ page: 'github' })}>Put it on GitHub</Key>}</div>
    {status.files.length > 0 ? <section className="group"><h2>{some(chosen.length, 'file')} to commit</h2><div className="stack" style={{ gap: 8 }}>
      <Area name="What changed" hideName rows={2} placeholder="What changed, in a few words" value={message} onChange={setMessage} />
      <div className="rows">{(open ? status.files : status.files.slice(0, 5)).map((file) => { const on = !left.includes(file.path); return <button key={file.path} type="button" className="row" role="checkbox" aria-checked={on} onClick={() => setLeft(on ? [...left, file.path] : left.filter((path) => path !== file.path))}><span className="row-in" style={on ? undefined : { opacity: .5 }}><b>{last(file.path)}</b><small>{where(STATE[file.state], file.path)}</small></span><span className="row-check">{on && <Icon name="check" size={18} />}</span></button> })}{status.files.length > 5 && !open && <Row title={`Show ${status.files.length - 5} more`} end={<i />} onClick={() => setOpen(true)} />}</div>
      <div className="keys keys-two"><Key wide onClick={() => go({ page: 'commit', project: project.id, title: 'Not committed yet' })}>Look</Key><Key wide kind="main" busy={busy === 'git.commit'} disabled={!message.trim() || !chosen.length || !!busy} onClick={() => void commit()}>Commit</Key></div>
    </div></section> : <p className="about" style={{ padding: '0 6px 22px' }}>Everything is committed.</p>}
    {view.log.length > 0 && <Group title="Before">{view.log.map((each) => <Row key={each.id} title={each.title} about={`${each.who}, ${when(each.at)}`} end={<span className="row-end code" style={{ fontSize: 13 }}>{each.id}</span>} onClick={() => go({ page: 'commit', project: project.id, commit: each.id, title: each.title })} />)}</Group>}
    <Sheet open={branches} onClose={() => setBranches(false)} title="Branches"><div className="rows"><Row icon="plus" title="New branch from here" end={<i />} onClick={() => { setBranches(false); void sure({ title: 'New branch', field: { name: 'Name', hint: 'new-header', code: true }, yes: 'Make it' }).then((yes) => yes && void run('git.switch', { name: yes.text, new: true }, `Now on ${yes.text}`)) }} />
      {view.branches.filter((branch) => !branch.remote || !view.branches.some((each) => !each.remote && branch.name.endsWith(`/${each.name}`))).map((branch) => <Row key={branch.name} icon="branch" title={branch.name} about={`${branch.remote ? `On ${hub}, ` : ''}${ago(branch.at)}`} chosen={branch.now} onClick={() => { setBranches(false); if (!branch.now) void run('git.switch', { name: branch.name }, `Now on ${branch.name}`) }} />)}</div></Sheet>
  </div>
}
export function CommitPage({ project, commit, title }: { project: Id; commit?: string; title: string }) {
  const [text, setText] = useState<string | null>(null)
  useEffect(() => { void ask<string>('git.show', { project, commit }).then(setText, (why: Error) => { setText(''); say(why.message, true) }) }, [project, commit])
  const [head, ...files] = (text ?? '').split(/^diff --git .*$/m)
  const names = [...(text ?? '').matchAll(/^diff --git a\/(.*) b\/(.*)$/gm)].map((found) => found[2])
  return <Page title={title} about={commit}>{text === null ? <Waits /> : !text.trim() ? <None icon="check" title="No difference" /> : <>{commit && <pre className="out" style={{ maxHeight: 'none', padding: '0 6px 16px' }}>{head.trim()}</pre>}{files.map((file, i) => <div key={i} className="piece" style={{ margin: '0 0 8px' }}><header><span>{names[i]}</span></header><Diff lines={file.split('\n').filter((line) => /^[-+ @]/.test(line) && !/^(---|\+\+\+) /.test(line))} /></div>)}</>}</Page>
}

// What keeps running ---------------------------------------------------------------------------

function Running({ project }: { project: Id }) {
  const apps = useServer()!.apps.filter((app) => app.project === project)
  const start = async () => { const yes = await sure({ title: 'Start a program', text: 'It keeps running while your phone is away, until you stop it or the server restarts.', field: { name: 'Command', hint: 'npm run dev', code: true }, yes: 'Start' }); if (!yes) return; const app = await act<{ id: Id }>('app.new', { project, command: yes.text }); if (app) go({ page: 'app', id: app.id }) }
  if (!apps.length) return <None icon="play" title="Nothing runs here" keys={<Key kind="main" icon="play" onClick={() => void start()}>Start a program</Key>}>Sites and other programs that agents or you start show up here. You can open them on this phone.</None>
  return <div className="scroll"><div className="rows">{apps.map((app) => <Row key={app.id} icon={app.running ? 'play' : 'stop'} color={app.running ? 'var(--good)' : undefined} title={app.name} about={app.running ? ago(app.since) === 'now' ? 'Just started' : `Running for ${ago(app.since)}` : `Ended${app.code ? ` with ${app.code}` : ''}`} onClick={() => go({ page: 'app', id: app.id })} />)}</div><div style={{ height: 14 }} /><Key wide icon="play" onClick={() => void start()}>Start a program</Key></div>
}

// How agents work here --------------------------------------------------------------------------

function Rules({ project }: { project: Project }) {
  const [about, setAbout] = useState(project.about)
  const [check, setCheck] = useState(project.check)
  const [memory, setMemory] = useState<string | null>(null)
  const [skills, setSkills] = useState<Skill[]>([])
  const [open, setOpen] = useState(false)
  const [text, setText] = useState('')
  useEffect(() => { void ask<string>('project.memory', { id: project.id }).then((text) => { setMemory(text); setText(text) }, () => {}); void ask<Skill[]>('skills', { project: project.id }).then((all) => setSkills(all.filter((skill) => skill.project)), () => {}) }, [project.id])
  const save = (change: Partial<Project>) => act('project.set', { ...project, about, check, ...change })
  const changed = about !== project.about || check !== project.check
  return <div className="scroll"><div className="stack" style={{ marginBottom: 24 }}>
    <Area name="What agents should know here" value={about} onChange={setAbout} placeholder="Use TypeScript. Keep the design black and simple." about="They read AGENTS.md in the project too, if there is one." />
    <Field name="Your check" code value={check} onChange={setCheck} placeholder="npm test" about="Runs after an agent changed something. It may only say it is done when this passes." />
    {changed && <Key wide kind="main" onClick={() => void save({}).then((done) => done !== undefined && say('Saved'))}>Save</Key>}
  </div>
    <Group title="What they may do"><Toggle icon="globe" title="Internet for commands" about="Off, commands of agents reach nothing outside. Installing packages needs it" on={!project.no_internet} onChange={(on) => void save({ no_internet: !on })} />{project.allowed.map((rule) => <Row key={rule} icon="check" title={<span className="code" style={{ fontSize: 14 }}>{rule}</span>} about="Always allowed" end={<Bare icon="close" size={16} label={`Ask again about ${rule}`} onClick={() => void save({ allowed: project.allowed.filter((each) => each !== rule) })} />} />)}</Group>
    <Group title="What they remember"><Row icon="bulb" title={memory?.trim() ? some(memory.trim().split('\n').length, 'line') : 'Nothing yet'} about="Notes agents made for later" onClick={() => setOpen(true)} /></Group>
    {skills.length > 0 && <Group title="Skills of this project">{skills.map((skill) => <Row key={skill.name} icon="book" title={spoken(skill.name)} about={skill.about} onClick={() => go({ page: 'skill', name: skill.name, project: project.id })} />)}</Group>}
    <Sheet open={open} onClose={() => setOpen(false)} title="What they remember" tall><div className="stack"><Area name="Notes" hideName rows={14} value={text} onChange={setText} placeholder="Agents write here what is worth knowing next time. You can change it." /><Key wide kind="main" disabled={text === memory} onClick={() => void act('project.set_memory', { id: project.id, text }).then((done) => { if (done !== undefined) { setMemory(text); setOpen(false) } })}>Save</Key></div></Sheet>
  </div>
}
