import { AnimatePresence, motion } from 'motion/react'
import { useEffect, useState } from 'react'
import { Icon, type IconName } from '../icons'
import { native } from '../native'
import { cover, go, instead } from '../nav'
import { Nine } from '../parts/Nine'
import { Area, Bare, Field, Key, None, Page, Row, SPRING, Waits } from '../parts/Ui'
import { act, ask, say, useServer } from '../store'
import type { Entry, Id, Project } from '../types'
import { ago, folderOf, last, short, some } from '../words'

export default function Projects() {
  const server = useServer()!
  const lastOf = (id: Id) => Math.max(0, ...server.chats.filter((chat) => chat.project === id).map((chat) => chat.at))
  const all = [...server.projects].sort((a, b) => Math.max(lastOf(b.id), b.made) - Math.max(lastOf(a.id), a.made))
  return <>
    <header className="top"><h1>Projects</h1><Bare icon="plus" label="New project" onClick={() => go({ page: 'newproject' })} /></header>
    <div className="scroll">
      {!all.length ? <None icon="folder" title="No project yet" keys={<Key kind="main" icon="plus" onClick={() => go({ page: 'newproject' })}>New project</Key>}>A project is a folder on your server that agents work in.</None>
        : <div className="rows">{all.map((project) => { const chats = server.chats.filter((chat) => chat.project === project.id); const works = chats.filter((chat) => chat.mood === 'working').length, asks = chats.filter((chat) => chat.mood === 'asking').length, runs = server.apps.filter((app) => app.project === project.id && app.running).length; return (
          <button key={project.id} type="button" className="agent-row" onClick={() => go({ page: 'project', id: project.id })}><span className="row-icon"><Icon name="folder" size={22} /></span><span className="agent-in"><b>{project.name}</b><small>{short(project.folder, `/home/${server.about.user}`)}</small><span className="agent-where">{chats.length ? some(chats.length, 'chat') : 'No chat yet'}{runs > 0 && `, ${some(runs, 'program')} running`}</span></span>
            <span className="agent-end">{asks > 0 ? <em className="asks" style={{ fontStyle: 'normal' }}>{asks} asks</em> : works > 0 ? <Nine /> : lastOf(project.id) > 0 && <span>{ago(lastOf(project.id))}</span>}</span></button>) })}</div>}
    </div>
  </>
}

interface Repo { name: string; about: string | null; url: string; private: boolean; at: string }
type From = 'empty' | 'github' | 'address' | 'folder'
const FROM: { id: From; icon: IconName; name: string; about: string }[] = [
  { id: 'empty', icon: 'plus', name: 'Start empty', about: 'A new folder, with Git in it from the start' },
  { id: 'github', icon: 'github', name: 'One of yours on GitHub', about: 'Choose from your repositories' },
  { id: 'address', icon: 'link', name: 'A Git address', about: 'Any repository you can reach' },
  { id: 'folder', icon: 'folder', name: 'A folder that is there', about: 'Already on your server' },
]
/** A project in three steps: where it comes from, which one, and what agents should know. */
export function NewProjectPage() {
  const server = useServer()!
  const [step, setStep] = useState(0)
  const [way, setWay] = useState(1)
  const [from, setFrom] = useState<From>('empty')
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [folder, setFolder] = useState('')
  const [about, setAbout] = useState('')
  const [check, setCheck] = useState('')
  const [find, setFind] = useState('')
  const [busy, setBusy] = useState(false)
  const [bad, setBad] = useState('')
  const [repos, setRepos] = useState<Repo[] | null>(null)
  const move = (to: number) => { (document.activeElement as HTMLElement | null)?.blur?.(); setBad(''); setWay(to > step ? 1 : -1); setStep(to) }
  // Back goes one step back first.
  useEffect(() => (step > 0 && !busy ? cover(() => move(step - 1)) : undefined), [step, busy])
  useEffect(() => { if (step === 1 && from === 'github' && server.secrets.github && !repos) void ask<Repo[]>('github.repos').then(setRepos, (why: Error) => { setRepos([]); setBad(why.message) }) }, [step, from, server.secrets.github])
  const called = (address: string) => last(address.replace(/\.git\/?$/, '').replace(/:/g, '/'))
  // As the server names it.
  const slug = name.trim().replace(/[^\p{L}\p{N}._-]/gu, '-').replace(/^[-.]+|[-.]+$/g, '')
  const taken = server.projects.some((project) => project.name.toLowerCase() === name.trim().toLowerCase())
  const home = `/home/${server.about.user}`
  const source = from === 'folder' ? short(folder, home) : from === 'empty' ? `${short(server.config.projects, home)}/${slug || '…'}` : url.replace(/^https?:\/\//, '')
  const make = async () => {
    setBusy(true); setBad('')
    try {
      const project = await ask<Project>(from === 'folder' ? 'project.add' : from === 'empty' ? 'project.new' : 'project.clone', from === 'folder' ? { folder, name: name.trim() } : { name: name.trim(), url }, 1_800_000)
      if (about.trim() || check.trim()) await act('project.set', { ...project, about: about.trim(), check: check.trim() })
      native.buzz('yes')
      localStorage.setItem('project', project.id)
      instead({ page: 'project', id: project.id })
    } catch (why) { setBad((why as Error).message); setBusy(false) }
  }
  const NAMES = ['Where does it come from?', { empty: 'What is it called?', github: 'Which repository?', address: 'Where is it?', folder: 'Which folder?' }[from], 'What should agents know?']
  const next = step === 1 && (from === 'empty' ? <Key wide kind="main" disabled={!slug || taken} onClick={() => move(2)}>Next</Key> : from === 'address' ? <Key wide kind="main" disabled={!/^(https?:\/\/|git@|ssh:\/\/)[^\s]+[/:][^\s]+$/.test(url.trim()) && !/^[\w.-]+\/[\w.-]+$/.test(url.trim())} onClick={() => { const whole = /^[\w.-]+\/[\w.-]+$/.test(url.trim()) ? `https://github.com/${url.trim()}` : url.trim(); setUrl(whole); setName(called(whole)); move(2) }}>Next</Key> : null)
    || step === 2 && <Key wide kind="main" busy={busy} disabled={!name.trim()} onClick={() => void make()}>{busy ? from === 'empty' || from === 'folder' ? 'Making it' : 'Getting it' : 'Make the project'}</Key>
  return <Page title="New project" about={`Step ${step + 1} of 3`} flat foot={next || undefined}>
    <div className="flow-at" aria-hidden="true">{[0, 1, 2].map((each) => <i key={each} data-on={each <= step} />)}</div>
    <div className="flow"><AnimatePresence mode="popLayout" initial={false} custom={way}><motion.div key={step} className="scroll" custom={way} variants={{ in: (way: number) => ({ x: `${way * 40}%`, opacity: 0 }), now: { x: 0, opacity: 1 }, out: (way: number) => ({ x: `${way * -40}%`, opacity: 0 }) }} initial="in" animate="now" exit="out" transition={SPRING}>
      <h2 className="flow-name">{NAMES[step]}</h2>
      {bad && <p className="feed-note" data-bad="true" role="alert" style={{ marginBottom: 14 }}>{bad}</p>}
      {step === 0 && <div className="rows">{FROM.map((each) => <Row key={each.id} icon={each.icon} title={each.name} about={each.about} onClick={() => { setFrom(each.id); if (each.id !== from) { setName(''); setUrl(''); setFolder('') } move(1) }} />)}</div>}
      {step === 1 && from === 'empty' && <form onSubmit={(event) => { event.preventDefault(); if (slug && !taken) move(2) }}><Field name="Name" value={name} onChange={setName} placeholder="My shop" autoFocus bad={taken ? 'There is a project with this name' : undefined} about={slug ? `Its folder will be ${source}` : 'Its folder gets the same name.'} /></form>}
      {step === 1 && from === 'address' && <div className="stack"><Field name="Address" code inputMode="url" value={url} onChange={setUrl} placeholder="owner/name or https://…" autoFocus about={server.secrets.github ? 'Your GitHub token is used for private ones.' : 'For private ones on GitHub, add your token first.'} /><Key wide icon="copy" onClick={() => void native.paste().then((text) => (text ? setUrl(text.trim()) : say('There is nothing to paste')))}>Paste</Key></div>}
      {step === 1 && from === 'github' && (!server.secrets.github ? <None icon="github" title="Connect GitHub first" keys={<Key kind="main" onClick={() => go({ page: 'github' })}>Add your token</Key>}>Then your repositories show up here, private ones too.</None> : !repos ? <Waits /> : <>
        <label className="find"><Icon name="search" size={18} /><span className="sr">Find a repository</span><input value={find} placeholder={`Find in ${repos.length}`} autoCapitalize="none" onChange={(event) => setFind(event.target.value)} /></label>
        <div className="rows">{repos.filter((repo) => repo.name.toLowerCase().includes(find.toLowerCase())).slice(0, 100).map((repo) => <Row key={repo.name} icon={repo.private ? 'lock' : 'github'} title={repo.name} about={<span className="one-line">{repo.about ?? `Changed ${ago(Date.parse(repo.at))} ago`}</span>} onClick={() => { setUrl(repo.url); setName(last(repo.name)); move(2) }} />)}</div></>)}
      {step === 1 && from === 'folder' && <PickFolder start={server.config.projects} onPick={(path) => { setFolder(path); setName(last(path)); move(2) }} />}
      {step === 2 && <div className="stack">
        <div className="rows"><Row icon={FROM.find((each) => each.id === from)!.icon} title={<span className="one-line">{source}</span>} about={FROM.find((each) => each.id === from)!.name} /></div>
        <Field name="Name" value={name} onChange={setName} />
        <Area name="Rules for this project" rows={4} value={about} onChange={setAbout} placeholder="Use TypeScript. Keep the design black and simple." about="Every agent hears this, whichever you choose. You can leave it empty and add it later." />
        <Field name="Your check" code value={check} onChange={setCheck} placeholder="npm test" about="Runs after something was changed, before it counts as done. Leave it empty if there is none." />
      </div>}
    </motion.div></AnimatePresence></div>
  </Page>
}

export function PickFolder({ onPick, start, busy }: { onPick: (path: string) => void; start: string; busy?: boolean }) {
  const [path, setPath] = useState(start)
  const [seen, setSeen] = useState<{ path: string; home: string; files: Entry[] } | null>(null)
  useEffect(() => { let on = true; void ask<typeof seen>('files', { path }).then((got) => on && setSeen(got), () => { if (on && path !== '~') setPath('~') }); return () => { on = false } }, [path])
  if (!seen) return <Waits />
  const folders = seen.files.filter((file) => file.folder && !file.name.startsWith('.'))
  return <div className="stack"><Key wide kind="main" busy={busy} onClick={() => onPick(seen.path)}>Use {last(seen.path)}</Key><p className="soft">{short(seen.path, seen.home)}</p><div className="rows">{seen.path !== '/' && <Row icon="back" title="One up" end={<i />} onClick={() => setPath(folderOf(seen.path))} />}{folders.map((folder) => <Row key={folder.name} icon="folder" title={folder.name} onClick={() => setPath(`${seen.path === '/' ? '' : seen.path}/${folder.name}`)} />)}{!folders.length && <Row title="No folders in here" />}</div></div>
}
