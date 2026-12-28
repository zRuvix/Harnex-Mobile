import { AnimatePresence, motion, MotionConfig } from 'motion/react'
import { lazy, Suspense, useEffect, useRef, useState } from 'react'
import { Icon, type IconName } from './icons'
import { hear, native, phone } from './native'
import { go, here, jump, show, usePlace, type Page as Where, type Tab } from './nav'
import { Key, None, Questions, Waits } from './parts/Ui'
import { Nine } from './parts/Nine'
import { keep } from './parts/Compose'
import { set, useServer, useStore } from './store'
import Browser from './pages/Browser'
import { AlertsPage, UpdatesPage } from './pages/Care'
import ChatPage, { HelperPage } from './pages/Chat'
import Chats from './pages/Chats'
import { AgentPage, AgentsPage } from './pages/Crew'
import { FilePage, FolderPage } from './pages/Files'
import { QueuePage, SchedulesPage, TaskPage } from './pages/Later'
import ProjectPage, { ChangesPage, CommitPage } from './pages/Project'
import Projects, { NewProjectPage } from './pages/Projects'
import Server, { AppPage, LogPage, Ports, Processes, Services } from './pages/Server'
import { AboutPage, AgentSettings, Devices, EndpointPage, GithubPage, LicensesPage, McpPage, ModelPage, Models, PhonePage, Servers, SettingsPage, SharedPage, SkillPage, UsagePage } from './pages/Settings'
import { Connect, Welcome } from './pages/Welcome'

const Terminal = lazy(() => import('./pages/Terminal'))
const TABS: { id: Tab; name: string; icon: IconName }[] = [{ id: 'home', name: 'Home', icon: 'home' }, { id: 'chats', name: 'Chats', icon: 'chat' }, { id: 'projects', name: 'Projects', icon: 'folder' }, { id: 'browser', name: 'Browser', icon: 'globe' }, { id: 'server', name: 'Server', icon: 'server' }]

function Shown({ page }: { page: Where }) {
  switch (page.page) {
    case 'chat': return <ChatPage id={page.id} project={page.project} />
    case 'helper': return <HelperPage {...page} />
    case 'newproject': return <NewProjectPage />
    case 'project': return <ProjectPage key={page.id} {...page} />
    case 'changes': return <ChangesPage {...page} />
    case 'commit': return <CommitPage {...page} />
    case 'file': return <FilePage key={page.path} path={page.path} />
    case 'folder': return <FolderPage path={page.path} start={page.start} />
    case 'app': return <AppPage id={page.id} />
    case 'terminal': return <Suspense fallback={<Waits />}><Terminal key={page.id} id={page.id} folder={page.folder} /></Suspense>
    case 'log': return <LogPage name={page.name} />
    case 'services': return <Services />
    case 'processes': return <Processes />
    case 'ports': return <Ports />
    case 'settings': return <SettingsPage />
    case 'agents': return <AgentsPage />
    case 'agent': return <AgentPage key={page.id} id={page.id} />
    case 'shared': return <SharedPage />
    case 'queue': return <QueuePage />
    case 'schedules': return <SchedulesPage />
    case 'task': return <TaskPage kind={page.kind} id={page.id} />
    case 'alerts': return <AlertsPage />
    case 'updates': return <UpdatesPage />
    case 'models': return <Models />
    case 'endpoint': return <EndpointPage id={page.id} />
    case 'model': return <ModelPage {...page} />
    case 'agentset': return <AgentSettings />
    case 'mcp': return <McpPage name={page.name} />
    case 'skill': return <SkillPage name={page.name} project={page.project} />
    case 'github': return <GithubPage />
    case 'phone': return <PhonePage />
    case 'servers': return <Servers />
    case 'devices': return <Devices />
    case 'usage': return <UsagePage />
    case 'about': return <AboutPage />
    case 'licenses': return <LicensesPage />
    case 'connect': return <Connect first={page.code ? 'code' : 'setup'} code={page.code} />
  }
}
const Home = () => <ChatPage tab />
const PLACES = { home: Home, chats: Chats, projects: Projects, browser: Browser, server: Server }
/** These show something that moves, so they rest while nobody looks. */
const LIVE = new Set<Tab>(['server', 'browser'])

/** With the keyboard up there is no room for the places, and nobody looks for them. */
function useKeyboard() {
  const [up, setUp] = useState(false)
  useEffect(() => { let most = innerHeight, width = innerWidth; const on = () => { if (innerWidth !== width) { width = innerWidth; most = innerHeight } most = Math.max(most, innerHeight); setUp(most - innerHeight > 140) }; addEventListener('resize', on); return () => removeEventListener('resize', on) }, [])
  return up
}

const SLIDE = { type: 'spring', stiffness: 420, damping: 42, mass: 0.9 } as const
/** Back slides a page away. One that became another is simply gone. */
const LEAVES = { away: (way: string) => (way === 'over' ? { opacity: 0, transition: { duration: 0 } } : { x: '100%' }) }
export default function App() {
  const place = usePlace()
  const server = useServer()
  const link = useStore((state) => state.link)
  const me = useStore((state) => state.phone)
  const [code, setCode] = useState<string>()
  const typing = useKeyboard()
  const visited = useRef(new Set<Tab>())
  visited.current.add(place.tab)
  const asking = useStore((state) => state.server?.chats.filter((chat) => chat.mood === 'asking').length ?? 0)
  const works = useStore((state) => state.server?.chats.some((chat) => chat.mood === 'working') ?? false)

  useEffect(() => {
    const off = [
      hear<{ top: number; bottom: number }>('insets', ({ top, bottom }) => { document.documentElement.style.setProperty('--top', `${top}px`); document.documentElement.style.setProperty('--bottom', `${bottom}px`) }),
      // From a notification, a link or another app.
      hear<{ chat?: string; code?: string; text?: string; page?: string }>('open', ({ chat, code, text, page }) => {
        if (code) { setCode(code); if (phone().servers.length) go({ page: 'connect', code }) }
        else if (chat) { const top = here().stack.at(-1); if (!(top?.page === 'chat' && top.id === chat)) jump({ page: 'chat', id: chat }) }
        else if (text) { keep('new', text); show('home'); dispatchEvent(new CustomEvent('words', { detail: { to: 'new', text } })) }
        else if (page === 'server') show('server')
      }),
    ]
    native.ready()
    return () => off.forEach((run) => run())
  }, [])

  if (!me.servers.length) return <Frame><Welcome key={code} code={code} /></Frame>
  if (!server) return <Frame>{place.stack.length ? <Shown page={place.stack.at(-1)!} /> : <Gate />}</Frame>
  const top = place.stack.length
  return (
    <Frame>
      <div className="root" data-under={top > 0} data-still={place.stack[0]?.still} inert={top > 0}>
        <LinkState link={link} />
        <main className="places">{TABS.map(({ id, name }) => { const Place = PLACES[id]; return visited.current.has(id) && <section key={id} className="place" hidden={place.tab !== id} aria-label={name}>{(!LIVE.has(id) || (place.tab === id && (!top || id === 'browser'))) && <Place />}</section> })}</main>
        <nav className="tabs" aria-label="Places" hidden={typing}>
          {TABS.map(({ id, name, icon }) => <button key={id} type="button" className="tab" aria-current={place.tab === id ? 'page' : undefined} onClick={() => { if (place.tab !== id) native.buzz('tick'); show(id) }}>{place.tab === id && <motion.i layoutId="tab-at" className="tab-at" transition={SLIDE} />}<Icon name={icon} size={23} /><span>{name}</span>{id === 'chats' && (asking > 0 ? <b className="badge" aria-label={`${asking} wait for you`}>{asking}</b> : works && <span className="tab-works"><Nine /></span>)}</button>)}
        </nav>
      </div>
      <AnimatePresence initial={false} custom={place.way}>
        {place.stack.map((page, i) => <motion.div key={page.key} className="stack-page" inert={i < top - 1} initial={page.still || place.way === 'over' ? false : { x: '100%' }} animate={{ x: i < top - 1 ? '-22%' : 0 }} custom={place.way} variants={LEAVES} exit="away" transition={SLIDE}>{i === top - 1 && <LinkState link={link} />}<div className="stack-in">{(i >= top - 2) && <Shown page={page} />}</div></motion.div>)}
      </AnimatePresence>
    </Frame>
  )
}

function Frame({ children }: { children: React.ReactNode }) {
  const toast = useStore((state) => state.toast)
  return <MotionConfig reducedMotion="user"><div className="app">{children}<Questions />
    <div aria-live="polite"><AnimatePresence>{toast && <motion.div key={toast.id} className="toast" data-bad={toast.bad} role={toast.bad ? 'alert' : 'status'} initial={{ opacity: 0, y: -28 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -20 }} transition={SLIDE}><span>{toast.text}</span>{toast.undo && <button type="button" onClick={toast.undo}>Undo</button>}<button type="button" aria-label="Close" onClick={() => set({ toast: null })}><Icon name="close" size={15} /></button></motion.div>}</AnimatePresence></div>
  </div></MotionConfig>
}

/** Says when the line is gone. A moment of it is not worth a word. */
function LinkState({ link }: { link: { state: string; why?: string } }) {
  const [late, setLate] = useState(false)
  const on = link.state === 'on'
  useEffect(() => { if (on) return setLate(false); const timer = setTimeout(() => setLate(true), 1600); return () => clearTimeout(timer) }, [on])
  if (on || !late) return null
  return <div className="line-state" role="status">{link.state === 'refused' ? <span>{link.why}</span> : <><i className="turn" /><span>{link.state === 'waiting' ? 'No connection. Trying again' : 'Connecting'}</span></>}{link.state === 'refused' ? <button type="button" onClick={() => go({ page: 'servers' })}>Servers</button> : <button type="button" onClick={() => native.retry()}>Now</button>}</div>
}

/** Before the server has said anything. */
function Gate() {
  const { link, me } = { link: useStore((state) => state.link), me: useStore((state) => state.phone) }
  const now = me.servers.find((each) => each.id === me.active)
  const bad = link.state === 'refused'
  return <div className="gate"><None icon={bad ? 'lock' : 'server'} title={bad ? 'It does not let this phone in' : link.state === 'waiting' ? 'The server does not answer' : `Connecting to ${now?.name ?? 'your server'}`}>{bad || link.state === 'waiting' ? link.why : now?.host}</None>
    <div className="gate-keys">{link.state === 'waiting' || bad ? <Key wide kind="main" icon="reload" onClick={() => native.retry()}>Try again</Key> : <div style={{ display: 'grid', placeItems: 'center', minHeight: 46 }}><i className="turn" /></div>}<Key wide onClick={() => go({ page: 'servers' })}>My servers</Key></div></div>
}
