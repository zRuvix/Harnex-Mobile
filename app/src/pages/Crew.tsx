/** The agents on the server: which are there, who is signed in, and what each works with. */
import { useEffect, useState } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { go } from '../nav'
import { Bare, Deeds, Group, Key, Meter, None, Page, Row, Secret, Segments, sure, Toggle, Waits } from '../parts/Ui'
import { Behind, Choose, runAgent } from '../parts/Work'
import { act, isOld, modelOf, nameOf, say, useServer } from '../store'
import type { Agent, Hired, Knob, Limit, Way } from '../types'
import { hasModel } from '../who'
import { ago, at, some } from '../words'

export const stateOf = (agent: Agent) => {
  if (agent.looking) return 'Looking at it'
  switch (agent.state) {
    case 'missing': return 'Not on your server'
    case 'off': return 'Turned off'
    case 'unknown': return 'Not looked at yet'
    case 'sign_in': return agent.hired.way === 'account' ? 'Not signed in' : agent.why || 'It needs a key'
    case 'broken': return agent.why || 'It does not work'
    case 'ready': return agent.hired.way === 'endpoint' ? `With your endpoint` : agent.hired.way === 'key' ? 'With your key' : [agent.account?.who || 'Connected', agent.account?.plan].filter(Boolean).join(', ')
  }
}
const newer = (agent: Agent) => !!agent.newest && !!agent.version && agent.state !== 'missing' && agent.newest !== agent.version && agent.newest.localeCompare(agent.version, undefined, { numeric: true }) > 0

export function AgentsPage() {
  const server = useServer()!
  const all = server.agents
  // What was never looked at is looked at now, one after the other so that a small server is not kept busy.
  useEffect(() => { let on = true; void (async () => { for (const agent of all) if (on && agent.state === 'unknown') await act('agent.check', { id: agent.id }, 170_000) ; if (on && all.some((agent) => agent.state !== 'missing')) void act('agent.newest', {}, 60_000) })(); return () => { on = false } }, [])
  if (isOld(server)) return <Page title="Agents"><Behind /><None icon="team" title="More agents for your server">Claude Code, Codex and nineteen others come with the new version of the server.</None></Page>
  const there = all.filter((agent) => agent.state !== 'missing'), good = there.filter((agent) => agent.state === 'ready' || agent.state === 'unknown'), wait = there.filter((agent) => agent.state === 'sign_in' || agent.state === 'broken'), off = there.filter((agent) => agent.state === 'off'), missing = all.filter((agent) => agent.state === 'missing')
  const flip = (agent: Agent) => { native.buzz('tick'); void act('agent.set', { id: agent.id, hired: { ...agent.hired, off: !agent.hired.off } }) }
  const row = (agent: Agent) => <div key={agent.id} className="row"><button type="button" className="row-main" onClick={() => go({ page: 'agent', id: agent.id })}><span className="row-icon"><Mark icon={agent.icon} name={agent.name} size={24} /></span><span className="row-in"><b>{agent.name}</b><small className="one-line" data-bad={agent.state === 'broken'}>{stateOf(agent)}</small></span></button>{agent.looking && <i className="turn" />}{agent.state === 'missing' ? <Key onClick={() => void runAgent(agent.id, 'install')}>Get</Key> : agent.state === 'sign_in' ? <Key kind="main" onClick={() => go({ page: 'agent', id: agent.id })}>{agent.hired.way === 'account' ? 'Sign in' : 'Add a key'}</Key> : <button type="button" className="switch-key" role="switch" aria-checked={!agent.hired.off} aria-label={`Use ${agent.name}`} onClick={() => flip(agent)}><i className="switch" data-on={!agent.hired.off}><i /></i></button>}</div>
  const olds = there.filter(newer), pick = modelOf(server.config, server.config.pick)
  return <Page title="Agents" about={`${good.length + Number(hasModel(server))} connected, ${all.length + 1} to choose from`}>
    <Group title="Harnex's own"><Row mark={<Mark icon="harnex" name="Harnex" size={24} />} title="Harnex" about={!hasModel(server) ? 'Needs an endpoint of yours' : pick ? `With your endpoint, ${nameOf(pick.model)}` : 'With your endpoints'} onClick={() => go({ page: 'models' })} /></Group>
    {wait.length > 0 && <Group title="Needs you">{wait.map(row)}</Group>}
    {good.length > 0 && <Group title="Connected">{good.map(row)}</Group>}
    {off.length > 0 && <Group title="Turned off">{off.map(row)}</Group>}
    {olds.length > 0 && <Group title="Newer versions" about="Each one is updated by its makers' own installer.">{olds.map((agent) => <div key={agent.id} className="row"><span className="row-icon"><Mark icon={agent.icon} name={agent.name} size={22} /></span><span className="row-in"><b>{agent.name}</b><small>{agent.version}, there is {agent.newest}</small></span><Key onClick={() => void runAgent(agent.id, 'install')}>Update</Key></div>)}</Group>}
    {missing.length > 0 && <Group title="More to get" about="Each comes straight from its makers and is put into Harnex's own folder on your server. You sign in with your own account or plan.">{missing.map(row)}</Group>}
  </Page>
}

const CALLED: Record<string, string> = { '5 hours': '5-hour limit', Day: 'Daily limit', Week: 'Weekly limit', Month: 'Monthly limit', Plan: 'Limit' }
const called = (name: string) => { const [first, ...rest] = name.split(', '); return [CALLED[first] ?? first, ...rest].join(', ') }
/** How much of a plan is left, in the words of the ones who sell it: they all count down to nothing. */
export function Limits({ limits }: { limits: Limit[] }) {
  return <div className="limits">{limits.map((limit, i) => {
    const left = Math.max(0, 100 - Math.round(limit.used)), over = !!limit.resets && limit.resets <= Date.now()
    if (limit.loose) return <div key={i}><span><b>{limit.name}</b><small>{limit.amount}</small></span></div>
    return <div key={i}><span><b>{called(limit.name)}</b><small>{over ? 'Began anew' : `${left}% left`}</small></span><Meter value={over ? 1 : left / 100} dots={36} color={over ? '#8f8f8f' : left <= 10 ? 'var(--warn)' : left <= 30 ? '#ffd84d' : '#7be08f'} />{(limit.amount || limit.resets || limit.when) && <small>{[limit.amount, over ? 'Ask again for the new number' : limit.resets ? `Full again ${at(limit.resets)}` : limit.when && `Full again ${limit.when}`].filter(Boolean).join('. ')}</small>}</div>
  })}</div>
}
/** Whose plan it is. One person can have several, like their own and that of a company. */
export const whosePlan = (agent: Agent) => [agent.account?.plan, agent.account?.who].filter(Boolean).join(', ')

export function AgentPage({ id }: { id: string }) {
  const server = useServer()!
  const agent = server.agents.find((each) => each.id === id)
  const [more, setMore] = useState(false)
  const [key, setKey] = useState('')
  const [picking, setPicking] = useState(false)
  const [asking, setAsking] = useState(false)
  const ready = agent?.state === 'ready'
  const wantsPlan = ready && agent.hired.way === 'account' && agent.signs
  useEffect(() => { if (agent?.state === 'unknown') void act('agent.check', { id }, 170_000) }, [id])
  useEffect(() => { if (wantsPlan) void act('agent.plan', { id }, 100_000) }, [id, wantsPlan])
  if (!agent) return <Page title="Agent"><None icon="team" title="This server does not know it" /></Page>
  const { hired } = agent
  const save = (change: Partial<Hired>, secret?: string) => act('agent.set', { id, hired: { ...hired, ...change }, ...(secret !== undefined && { key: secret }) }, 60_000)
  const here = agent.state !== 'missing'
  const ways = ([['account', 'Its account', agent.signs], ['key', 'A key', agent.takes_key], ['endpoint', 'My endpoint', agent.takes_endpoint]] as [Way, string, boolean][]).filter(([, , can]) => can).map(([id, name]) => ({ id, name }))
  const models = server.config.endpoints.filter((endpoint) => agent.endpoints.includes(endpoint.id)).flatMap((endpoint) => endpoint.models.map((model) => ({ id: `${endpoint.id}\n${model.id}`, name: nameOf(model), about: endpoint.name })))
  const chosen = models.find((each) => each.id === `${hired.endpoint.endpoint}\n${hired.endpoint.model}`)
  const signOut = () => void sure({ title: `Sign out of ${agent.name}?`, text: 'Chats with it stay. To go on in them, sign in again.', yes: 'Sign out', danger: true }).then((yes) => yes && void runAgent(id, 'logout'))
  const lang = agent.takes.map((each) => ({ chat: 'OpenAI', responses: 'Responses', anthropic: 'Anthropic' }[each] ?? each)).join(' or ')
  return <Page title={agent.name} about={[agent.maker, agent.version].filter(Boolean).join(', ')} keys={<Bare icon="more" label="More" onClick={() => setMore(true)} />}>
    <section className="agent-top"><Mark icon={agent.icon} name={agent.name} size={60} /><h2>{agent.name}</h2><p data-bad={agent.state === 'broken'}>{stateOf(agent)}</p>
      <div className="keys">{!here ? <Key kind="main" icon="download" onClick={() => void runAgent(id, 'install')}>Get it</Key> : agent.state === 'off' ? null
        : hired.way === 'account' && agent.state === 'sign_in' ? <Key kind="main" icon="login" onClick={() => void runAgent(id, 'login')}>Sign in</Key>
          : agent.state === 'sign_in' ? null : <><Key icon="reload" busy={agent.looking} onClick={() => void act('agent.check', { id }, 170_000)}>Look again</Key><Key icon="terminal" onClick={() => void runAgent(id, 'open')}>Open it</Key></>}</div>
    </section>
    {agent.care && hired.way === 'account' && <p className="care">{agent.care}</p>}
    {here && <>
      {(hired.way === 'account' || !agent.signs) && agent.state === 'sign_in' && agent.login_note && <p className="about" style={{ padding: '0 6px 20px', textAlign: 'center' }}>{agent.login_note}</p>}
      <Group><Toggle icon="power" title="Use it" about="Off, nothing starts it, and it is not offered in chats" on={!hired.off} onChange={(on) => void save({ off: !on })} /></Group>
      {ways.length > 1 && <section className="group"><h2>What it works with</h2><Segments label="What it works with" value={hired.way} onChange={(way) => void save({ way, ...(way === 'endpoint' && !chosen && models[0] && { endpoint: { endpoint: models[0].id.split('\n')[0], model: models[0].id.split('\n')[1] } }) })} all={ways} /></section>}
      {hired.way === 'account' && agent.signs && <Group about="You sign in with the program itself. Harnex never sees or keeps your password or its token."><Row icon="user" title={agent.account?.signed_in ? agent.account.who || 'Signed in' : ready ? 'Connected' : 'Nobody is signed in'} about={agent.account?.plan || (ready && !agent.account ? 'It does not say as whom' : undefined)} end={agent.account?.signed_in || ready ? agent.logs_out ? <Key onClick={signOut}>Sign out</Key> : <i /> : agent.state === 'sign_in' ? <i /> : <Key onClick={() => void runAgent(id, 'login')}>Sign in</Key>} />{ready && <Row icon="login" title="Use another account" about="Signs in again" end={<i />} onClick={() => void runAgent(id, 'login')} />}</Group>}
      {hired.way === 'key' && <div className="stack" style={{ marginBottom: 24 }}><Secret name="Key" value={key} onChange={setKey} placeholder={agent.key ? 'Kept on your server' : 'Your key'} about="It is kept on your server and given to this agent alone. What it uses is billed by whoever made the key." /><div className="keys keys-two">{agent.key_page && <Key wide icon="out" onClick={() => native.browse(agent.key_page)}>Make one</Key>}<Key wide kind="main" disabled={!key.trim()} onClick={() => void save({}, key).then((done) => { if (done !== undefined) { setKey(''); say('Saved') } })}>Save</Key></div></div>}
      {hired.way === 'endpoint' && <Group about={`It speaks ${lang} and uses the key you saved for that endpoint.`}>{models.length ? <Row icon="sparkle" title={chosen?.name ?? 'Choose a model'} about={chosen?.about ?? 'None is chosen yet'} onClick={() => setPicking(true)} /> : <Row icon="plus" title="Add an endpoint" about={`One that speaks ${lang}`} onClick={() => go({ page: 'endpoint' })} />}</Group>}
      {wantsPlan && <section className="group"><h2>What is left of your plan</h2><div className="card">{!agent.plan ? <Waits label="Asking it" /> : agent.plan.limits?.length ? <><Limits limits={agent.plan.limits} /><button type="button" className="did-key" disabled={asking} onClick={() => { setAsking(true); void act('agent.plan', { id, again: true }, 100_000).then(() => setAsking(false)) }}>{asking ? <i className="turn" /> : <Icon name="reload" size={15} />}<span>Asked {ago(agent.plan.at) === 'now' ? 'just now' : `${ago(agent.plan.at)} ago`}</span></button></> : <p className="soft">{agent.plan.limits ? 'It says that there is no limit to show for this account.' : `${agent.name} does not tell how much of a plan is used. When a limit is reached, the chat says so.`}</p>}</div></section>}
      <Group title="Its own settings">{agent.helpers && <Toggle title="It may start helpers" about="They work on parts at the same time, and use more" on={hired.helpers} onChange={(helpers) => void save({ helpers })} />}{agent.knobs.map((knob) => <KnobRow key={knob.id} knob={knob} value={hired.knobs[knob.id] ?? ''} onChange={(value) => { const { [knob.id]: _, ...rest } = hired.knobs; void save({ knobs: value ? { ...rest, [knob.id]: value } : rest }) }} />)}
        <Row title="More words to start it with" about={hired.args ? <span className="code">{hired.args}</span> : 'None'} onClick={() => void sure({ title: 'More words to start it with', text: 'They are put behind its name, like in a terminal.', field: { name: 'Words', value: hired.args, code: true, empty: true }, yes: 'Save' }).then((yes) => yes && void save({ args: yes.text }))} /></Group>
      <Group title="On your server"><Row icon="box" title={`Version ${agent.version || 'not known'}`} about={newer(agent) ? `There is ${agent.newest}` : agent.newest ? 'The newest' : undefined} end={newer(agent) ? <Key onClick={() => void runAgent(id, 'install')}>Update</Key> : <i />} onClick={undefined} /><Row icon="folder" title={agent.ours ? "In Harnex's own folder" : 'It was there before'} about={<span className="one-line">{agent.program}</span>} /></Group>
    </>}
    {!here && <p className="about" style={{ textAlign: 'center' }}>It comes from {agent.source}.</p>}
    <Choose open={picking} onClose={() => setPicking(false)} title="Model" all={models} now={chosen?.id} onPick={(both) => { const [endpoint, model] = both.split('\n'); void save({ endpoint: { endpoint, model } }) }} />
    <Deeds open={more} onClose={() => setMore(false)} title={agent.name} all={[
      { icon: 'book', name: 'Its documentation', run: () => native.browse(agent.docs) },
      here && { icon: 'download', name: 'Install it again', about: 'Gets the newest version', run: () => void runAgent(id, 'install') },
      here && { icon: 'file', name: 'Where the program is', about: hired.program || 'Found by itself', run: () => void sure({ title: 'Where the program is', field: { name: 'Path', value: hired.program || agent.program || '', code: true, empty: true }, yes: 'Save' }).then((yes) => yes && void save({ program: yes.text })) },
      agent.ours && { icon: 'trash', name: 'Remove it from the server', danger: true, run: () => void sure({ title: `Remove ${agent.name}?`, text: 'The program is removed. Your chats with it stay, and so does its own folder with its sign-in.', yes: 'Remove', danger: true }).then((yes) => yes && void runAgent(id, 'remove')) },
    ]} />
  </Page>
}

function KnobRow({ knob, value, onChange }: { knob: Knob; value: string; onChange: (value: string) => void }) {
  const [open, setOpen] = useState(false)
  if (knob.as === 'switch') return <Toggle title={knob.name} about={knob.about || undefined} on={value === 'true'} onChange={(on) => onChange(on ? 'true' : '')} />
  if (knob.as === 'pick') return <><Row title={knob.name} about={knob.of.find(([id]) => id === value)?.[1] ?? (knob.about || 'As usual')} onClick={() => setOpen(true)} /><Choose open={open} onClose={() => setOpen(false)} title={knob.name} now={value} all={[{ id: '', name: 'As usual' }, ...knob.of.filter(([id]) => id).map(([id, name]) => ({ id, name }))]} onPick={onChange} /></>
  return <Row title={knob.name} about={value ? <span className="code">{value}</span> : knob.about || 'Not set'} onClick={() => void sure({ title: knob.name, text: knob.about, field: { name: knob.name, value: value, code: true, empty: true }, yes: 'Save' }).then((yes) => yes && onChange(yes.text))} />
}
export const countAgents = (agents: Agent[]) => some(agents.filter((agent) => agent.state === 'ready').length, 'agent')
