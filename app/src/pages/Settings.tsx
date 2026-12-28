import { useEffect, useState, type CSSProperties } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { back, go } from '../nav'
import { ModeSheet } from '../parts/Compose'
import { Picker } from '../parts/Picker'
import { Behind } from '../parts/Work'
import { Limits, whosePlan } from './Crew'
import { Area, Bare, Deeds, Field, Group, Key, Meter, None, Page, Row, Secret, Segments, Sheet, sure, Toggle, useEdits, Waits } from '../parts/Ui'
import { Copy } from '../parts/Words'
import { act, ask, isOld, modelOf, nameOf, saveConfig, say, useServer, useStore } from '../store'
import type { Config, Device, Endpoint, Id, Kind, McpServer, Model, Skill } from '../types'
import { ago, at, count, EFFORTS, MODES, money, size, some, spoken } from '../words'
import { HARNEX, whoOf } from '../who'

export function SettingsPage() {
  const server = useServer()!
  const phone = useStore((state) => state.phone)
  const { config } = server
  const pick = modelOf(config, config.pick), old = isOld(server)
  const ready = server.agents.filter((agent) => agent.state === 'ready' || agent.state === 'unknown').length, wait = server.agents.filter((agent) => agent.state === 'sign_in' || agent.state === 'broken').length
  const waiting = server.queue.jobs.filter((job) => job.state === 'waiting').length, planned = server.schedules.filter((each) => each.on)
  const next = Math.min(...planned.map((each) => each.next).filter(Boolean))
  return <Page title="Settings">
    <Behind />
    <Group title="Agents">
      <Row icon="team" title="Agents" about={old ? '21 to choose from, after the update' : [ready ? `${ready} connected` : 'None connected yet', wait && `${wait} need you`].filter(Boolean).join(', ')} onClick={() => go({ page: 'agents' })} />
      <Row icon="sparkle" title="Endpoints and models" about={pick ? `${nameOf(pick.model)} from ${pick.endpoint.name}` : 'Your own, for Harnex and others'} onClick={() => go({ page: 'models' })} />
      <Row icon="layers" title="Rules, skills and tools" about="The same for every agent" onClick={() => go({ page: 'shared' })} />
      <Row icon="shield" title="Freedom and limits" about={`New chats start in ${MODES.find((mode) => mode.id === config.mode)!.name}${config.most_tokens ? `, ${count(config.most_tokens)} tokens a day` : ''}`} onClick={() => go({ page: 'agentset' })} />
      <Row icon="chart" title="Usage and plans" about="Tokens, cost and what is left" onClick={() => go({ page: 'usage' })} />
    </Group>
    <Group title="Projects"><Row icon="github" title="GitHub and new projects" about={server.secrets.github ? 'Your token is set' : 'For private repositories and for sending work there'} onClick={() => go({ page: 'github' })} /></Group>
    {!old && <Group title="By itself">
      <Row icon="calendar" title="Scheduled tasks" about={planned.length ? `${some(planned.length, 'task')}${Number.isFinite(next) ? `, next ${at(next)}` : ''}` : 'Agents that start at set times'} onClick={() => go({ page: 'schedules' })} />
      <Row icon="tasks" title="Queue" about={waiting ? `${some(waiting, 'task')} waiting` : 'One task after the other'} onClick={() => go({ page: 'queue' })} />
    </Group>}
    <Group title="This phone"><Row icon="lock" title="Notifications and lock" about={phone.notify.on && phone.notify.allowed ? 'You hear when an agent is done or asks' : 'Notifications are off'} onClick={() => go({ page: 'phone' })} /><Row icon="question" title="About" about={`Harnex ${phone.version}`} onClick={() => go({ page: 'about' })} /></Group>
  </Page>
}

// Models --------------------------------------------------------------------------------------

export function Models() {
  const { config, secrets } = useServer()!
  const [open, setOpen] = useState<'usual' | 'small' | null>(null)
  const usual = modelOf(config, config.pick), small = config.small && modelOf(config, config.small)
  return <Page title="Endpoints and models">
    <Group title="Your endpoints" about="An endpoint is an address that speaks like OpenAI or Anthropic. Your keys are kept on your server and never come back to the phone.">{config.endpoints.map((endpoint) => <Row key={endpoint.id} icon="globe" title={endpoint.name} about={`${some(endpoint.models.length, 'model')}${secrets.keys.includes(endpoint.id) ? '' : ', no key'}`} onClick={() => go({ page: 'endpoint', id: endpoint.id })} />)}<Row icon="plus" title="Add an endpoint" end={<i />} onClick={() => go({ page: 'endpoint' })} /></Group>
    {config.endpoints.some((endpoint) => endpoint.models.length) && <Group title="Which one is used"><Row icon="sparkle" title="Usual model" about={usual ? nameOf(usual.model) : 'None'} onClick={() => setOpen('usual')} /><Row icon="bolt" title="Small model" about={small ? nameOf(small.model) : 'The usual one'} onClick={() => setOpen('small')} />{small && <Row icon="reset" title="Use the usual one for small things too" end={<i />} onClick={() => void saveConfig({ small: null })} />}</Group>}
    {config.endpoints.length > 0 && <p className="about">The small one gives chats their names and looks around for helpers. A cheap and fast one saves money there.</p>}
    <Picker only="own" open={open === 'usual'} onClose={() => setOpen(null)} title="Usual model" now={{ agent: '', options: {}, pick: config.pick, mode: config.mode, effort: config.effort }} onPick={({ pick }) => pick && void saveConfig({ pick })} />
    <Picker only="own" open={open === 'small'} onClose={() => setOpen(null)} title="Small model" now={{ agent: '', options: {}, pick: config.small ?? { endpoint: '', model: '' }, mode: config.mode, effort: config.effort }} onPick={({ pick: small }) => small && void saveConfig({ small })} />
  </Page>
}

const KINDS: { id: Kind; name: string; about: string }[] = [{ id: 'openai', name: 'OpenAI', about: 'Most of them speak this: chat completions' }, { id: 'responses', name: 'Responses', about: 'The newer way of OpenAI' }, { id: 'anthropic', name: 'Anthropic', about: 'Claude, and others that speak like it' }]
interface Tried { ok: boolean; tools: boolean; ms: number; said: string }
const fresh = (): Endpoint => ({ id: '', name: '', kind: 'openai', url: '', models: [] })
export function EndpointPage({ id }: { id?: Id }) {
  const { config, secrets } = useServer()!
  const saved = config.endpoints.find((each) => each.id === id)
  const [now, setNow] = useState<Endpoint>(saved ?? fresh())
  const [key, setKey] = useState('')
  const [found, setFound] = useState<Model[] | null>(null)
  const [finding, setFinding] = useState(false)
  const [find, setFind] = useState('')
  const [open, setOpen] = useState(false)
  const [tried, setTried] = useState<Record<string, Tried | 'now'>>({})
  const [busy, setBusy] = useState(false)
  const [more, setMore] = useState(false)
  const [headers, setHeaders] = useState(lines(saved?.headers ?? {}, ': '))
  // Coming back from a model's own page, what was changed there counts.
  useEffect(() => { if (saved) setNow((old) => ({ ...old, models: old.models.map((model) => saved.models.find((each) => each.id === model.id) ?? model) })) }, [saved])
  const whole = (): Endpoint => ({ ...now, url: now.url.trim(), name: now.name.trim() || host(now.url), headers: Object.fromEntries(headers.split('\n').map((line) => line.split(/:\s*(.*)/s)).filter(([name, value]) => name?.trim() && value).map(([name, value]) => [name.trim(), value.trim()])) })
  const good = /^https?:\/\/[^/\s]+/.test(now.url.trim())
  const leave = useEdits(!busy && (!!key || JSON.stringify(now) !== JSON.stringify(saved ?? fresh()) || headers !== lines(saved?.headers ?? {}, ': ')))
  const fetchModels = async () => { setFinding(true); const all = await act<Model[]>('endpoint.models', { endpoint: whole(), key }); setFinding(false); if (all) { setFound(all); setOpen(true) } }
  const test = async (model: Model) => { setTried((all) => ({ ...all, [model.id]: 'now' })); const result = await act<Tried>('endpoint.try', { endpoint: whole(), key, model }, 120_000); setTried(({ [model.id]: _, ...rest }) => (result ? { ...rest, [model.id]: result } : rest)) }
  const save = async () => {
    setBusy(true)
    const mine = { ...whole(), id: now.id || `e${Math.random().toString(16).slice(2, 14)}` }
    const done = await saveConfig({ endpoints: saved ? config.endpoints.map((each) => (each.id === mine.id ? mine : each)) : [...config.endpoints, mine] })
    if (done && key.trim()) await act('secret.set', { name: mine.id, value: key.trim() })
    setBusy(false)
    if (done) { say('Saved'); leave() }
  }
  const has = (model: Model) => now.models.some((each) => each.id === model.id)
  const flip = (model: Model) => setNow({ ...now, models: has(model) ? now.models.filter((each) => each.id !== model.id) : [...now.models, model] })
  const byHand = async () => { const yes = await sure({ title: 'Add a model', text: 'Its name as the endpoint knows it.', field: { name: 'Name', hint: 'gpt-5.2, claude-opus-5-6, qwen3-coder', code: true }, yes: 'Add' }); if (yes && !now.models.some((each) => each.id === yes.text)) setNow((old) => ({ ...old, models: [...old.models, { id: yes.text, context: 0, output: 0, vision: false }] })) }
  const shown = found?.filter((model) => model.id.toLowerCase().includes(find.toLowerCase()))
  return <Page title={saved ? saved.name : 'New endpoint'} keys={saved && <Bare icon="trash" label="Delete this endpoint" onClick={() => void sure({ title: `Delete ${saved.name}?`, text: 'Its key is deleted too. Chats that use it need another model then.', yes: 'Delete', danger: true }).then((yes) => { if (yes) { leave(); void saveConfig({ endpoints: config.endpoints.filter((each) => each.id !== saved.id) }) } })} />}
    foot={<Key wide kind="main" busy={busy} disabled={!good} onClick={() => void save()}>Save</Key>}>
    <div className="stack" style={{ marginBottom: 24 }}>
      <Field name="Address" code inputMode="url" value={now.url} onChange={(url) => setNow({ ...now, url, ...(/anthropic/i.test(url) && now.kind === 'openai' && { kind: 'anthropic' as const }) })} placeholder="https://api.example.com/v1" bad={now.url && !good ? 'It starts with https:// or http://' : undefined} about="The base URL, usually with /v1 at its end." />
      <Secret name="Key" value={key} onChange={setKey} placeholder={saved && secrets.keys.includes(saved.id) ? 'Kept on your server' : 'sk-…'} />
      <div className="field"><label>How it speaks</label><Segments label="How it speaks" value={now.kind} onChange={(kind) => setNow({ ...now, kind })} all={KINDS} /><p>{KINDS.find((kind) => kind.id === now.kind)!.about}</p></div>
      <Field name="Name" value={now.name} onChange={(name) => setNow({ ...now, name })} placeholder={good ? host(now.url) : 'What you call it'} />
      <button type="button" className="did-key" aria-expanded={more} style={{ padding: '0 4px' }} onClick={() => setMore(!more)}><span>More headers</span><Icon name="right" size={11} /></button>
      {more && <Area name="Headers" hideName code rows={3} value={headers} onChange={setHeaders} placeholder="X-My-Header: value" about="One on each line. Only when your endpoint asks for them." />}
    </div>
    <Group title="Models" about={now.models.length ? 'Test one before you use it. It has to be able to use tools.' : 'Choose which ones you want to use.'}>
      {now.models.map((model) => { const result = tried[model.id]; return <div key={model.id} className="row"><button type="button" className="row-in" disabled={!saved?.models.some((each) => each.id === model.id)} onClick={() => go({ page: 'model', endpoint: now.id, model: model.id })}><b>{nameOf(model)}</b><small style={result && result !== 'now' && !(result.ok && result.tools) ? { color: 'var(--warn)' } : undefined}>{!result ? model.id : result === 'now' ? 'Trying it' : result.ok && result.tools ? `Works, ${(result.ms / 1000).toFixed(1)} s` : result.ok ? 'It answers, but does not use tools. Agents need that' : result.said}</small></button><Key busy={result === 'now'} disabled={!good} onClick={() => void test(model)}>Test</Key><Bare icon="close" size={16} label={`Leave out ${nameOf(model)}`} onClick={() => flip(model)} /></div> })}
      <Row icon="download" title={finding ? 'Asking the endpoint' : 'Get its list'} end={finding ? <i className="turn" /> : <i />} onClick={() => good && !finding ? void fetchModels() : say('Write its address first', true)} />
      <Row icon="pen" title="Write a name" end={<i />} onClick={() => void byHand()} />
    </Group>
    <Sheet open={open} onClose={() => setOpen(false)} title={`${some(found?.length ?? 0, 'model')} there`} tall><label className="find" style={{ background: '#2a2a2a' }}><Icon name="search" size={18} /><span className="sr">Find a model</span><input value={find} placeholder="Find" autoCapitalize="none" onChange={(event) => setFind(event.target.value)} /></label><div className="rows">{shown?.slice(0, 200).map((model) => <Row key={model.id} title={nameOf(model)} about={[model.id !== nameOf(model) && model.id, model.context > 0 && `${count(model.context)} context`].filter(Boolean).join(', ') || undefined} chosen={has(model)} onClick={() => flip(model)} />)}{!shown?.length && <Row title="Nothing like that" />}</div></Sheet>
  </Page>
}
const host = (url: string) => { try { return new URL(url.trim()).hostname.replace(/^(api|www)\./, '') } catch { return 'Endpoint' } }

const first = (model?: Model) => ({ name: model?.name ?? '', context: `${model?.context || ''}`, output: `${model?.output || ''}`, vision: !!model?.vision, input: `${model?.price?.input ?? ''}`, out: `${model?.price?.output ?? ''}`, cached: `${model?.price?.cached ?? ''}` })
export function ModelPage({ endpoint: id, model: name }: { endpoint: Id; model: string }) {
  const { config } = useServer()!
  const endpoint = config.endpoints.find((each) => each.id === id), model = endpoint?.models.find((each) => each.id === name)
  const [now, setNow] = useState(() => first(model))
  const leave = useEdits(!!model && JSON.stringify(now) !== JSON.stringify(first(model)))
  if (!endpoint || !model) return <Page title="Model"><None icon="sparkle" title="Save the endpoint first" /></Page>
  const number = (text: string) => Number(text.replace(/[^\d.]/g, '')) || 0
  const field = (key: keyof typeof now) => ({ value: now[key] as string, onChange: (value: string) => setNow({ ...now, [key]: value }), inputMode: 'decimal' as const })
  const save = async () => { const mine: Model = { ...model, name: now.name.trim(), context: number(now.context), output: number(now.output), vision: now.vision, price: now.input || now.out ? { input: number(now.input), output: number(now.out), cached: number(now.cached) } : undefined }; if (await saveConfig({ endpoints: config.endpoints.map((each) => (each.id === id ? { ...each, models: each.models.map((old) => (old.id === name ? mine : old)) } : each)) })) { say('Saved'); leave() } }
  return <Page title={nameOf(model)} about={endpoint.name} foot={<Key wide kind="main" onClick={() => void save()}>Save</Key>}><div className="stack">
    <Field name="Name" value={now.name} placeholder={model.id} onChange={(name) => setNow({ ...now, name })} />
    <Field name="How much fits in" about="In tokens. When it is nearly full, the agent sums up what was said." {...field('context')} /><Field name="Longest answer" about="In tokens." {...field('output')} />
    <div className="rows"><Toggle icon="eye" title="It can look at pictures" on={now.vision} onChange={(vision) => setNow({ ...now, vision })} /></div>
    <Field name="Price of a million tokens in" about="In US dollars. Only to show you what it costs." placeholder="3.00" {...field('input')} /><Field name="Price of a million tokens out" placeholder="15.00" {...field('out')} /><Field name="Price of a million tokens from the cache" placeholder="0.30" {...field('cached')} />
  </div></Page>
}

// How agents work ------------------------------------------------------------------------------

export function AgentSettings() {
  const server = useServer()!
  const { config } = server
  const [tokens, setTokens] = useState(config.most_tokens ? `${config.most_tokens}` : '')
  const [open, setOpen] = useState<'mode' | 'effort' | null>(null)
  const mode = MODES.find((each) => each.id === config.mode)!, effort = EFFORTS.find((each) => each.id === config.effort)!
  const most = Number(tokens.replace(/\D/g, '')) || 0, changed = most !== config.most_tokens
  return <Page title="Freedom and limits" foot={changed && <Key wide kind="main" onClick={() => void saveConfig({ most_tokens: most }).then((done) => done && say('Saved'))}>Save</Key>}>
    <Group title="New chats start with" about="You can change both in every chat. How hard others think is chosen with their model."><Row icon={mode.icon} title={mode.name} about={mode.about} onClick={() => setOpen('mode')} /><Row icon="speed" title={`Harnex thinks: ${effort.name.toLowerCase()}`} about={effort.about} onClick={() => setOpen('effort')} /></Group>
    {!isOld(server) && <Group title="Limits of plans"><Toggle icon="repeat" title="Go on by itself" about="When a plan has room again, chats that stopped there go on, also at night" on={config.go_on} onChange={(go_on) => void saveConfig({ go_on })} /></Group>}
    <div className="stack">
      <Field name="Most tokens in a day" inputMode="numeric" value={tokens} onChange={setTokens} placeholder="No limit" about="All agents together. When it is reached, they stop and tell you." /></div>
    <ModeSheet open={open === 'mode'} onClose={() => setOpen(null)} now={config.mode} onPick={(mode) => { setOpen(null); void saveConfig({ mode }) }} />
    <Sheet open={open === 'effort'} onClose={() => setOpen(null)} title="How hard Harnex thinks"><div className="rows">{EFFORTS.map((each) => <Row key={each.id} title={each.name} about={each.about} chosen={each.id === config.effort} onClick={() => { setOpen(null); void saveConfig({ effort: each.id }) }} />)}</div></Sheet>
  </Page>
}

const SEARCH: { id: Config['search']; name: string; about: string }[] = [{ id: 'none', name: 'None', about: 'Agents can still open pages they know' }, { id: 'brave', name: 'Brave', about: 'Needs a key from Brave Search API' }, { id: 'tavily', name: 'Tavily', about: 'Needs a key from Tavily' }, { id: 'exa', name: 'Exa', about: 'Needs a key from Exa' }, { id: 'searxng', name: 'SearXNG', about: 'Your own, without a key' }]
/** Whoever answers gets the same rules, skills and MCP servers. */
export function SharedPage() {
  const server = useServer()!
  const { config, secrets, mcp } = server
  const [open, setOpen] = useState(false)
  const [skills, setSkills] = useState<Skill[]>([])
  const [key, setKey] = useState('')
  const [url, setUrl] = useState(config.search_url)
  const [about, setAbout] = useState(config.about)
  const shared = config.shared, share = (change: Partial<Config['shared']>) => void saveConfig({ shared: { ...config.shared, ...change } })
  useEffect(() => { void ask<Skill[]>('skills').then(setSkills, () => {}) }, [])
  useEdits(about !== config.about)
  const search = SEARCH.find((each) => each.id === config.search)!
  const STATE = { ready: 'Ready', starting: 'Starting', failed: 'Does not work', off: 'Off' }
  return <Page title="Rules, skills and tools" foot={about !== config.about && <Key wide kind="main" onClick={() => void saveConfig({ about }).then((done) => done && say('Saved'))}>Save the rules</Key>}>
    {shared && <Group about="Agents of others keep their own files too. This comes on top, and nothing of theirs is changed."><Toggle icon="list" title="Rules" about="What is written below" on={shared.rules} onChange={(rules) => share({ rules })} /><Toggle icon="book" title="Skills" on={shared.skills} onChange={(skills) => share({ skills })} /><Toggle icon="plug" title="MCP servers" on={shared.mcp} onChange={(mcp) => share({ mcp })} /></Group>}
    <div className="stack" style={{ marginBottom: 24 }}><Area name="Rules" rows={5} value={about} onChange={setAbout} placeholder="Answer in simple English. I like black and simple designs. I have no laptop, so everything has to work on the server." about="Every agent hears this in every chat." /></div>
    <Group title="Search on the web, for Harnex's own agent"><Row icon="search" title={search.name} about={search.about} onClick={() => setOpen(true)} /></Group>
    {config.search !== 'none' && <div className="stack" style={{ marginBottom: 24 }}>{config.search === 'searxng' ? <Field name="Its address" code value={url} onChange={setUrl} placeholder="http://127.0.0.1:8888" /> : <Secret name="Key" value={key} onChange={setKey} placeholder={secrets.search ? 'Kept on your server' : 'Your key'} />}{(key || url !== config.search_url) && <Key wide kind="main" onClick={() => void (config.search === 'searxng' ? saveConfig({ search_url: url }) : act('secret.set', { name: 'search', value: key })).then(() => { setKey(''); say('Saved') })}>Save</Key>}</div>}
    <Group title="MCP servers" about="They give agents more tools, like your database, Figma or Sentry.">{config.mcp.map((each) => { const state = mcp.find((state) => state.name === each.name); return <Row key={each.name} icon="plug" color={state?.state === 'failed' ? 'var(--warn)' : undefined} title={each.name} about={state ? state.state === 'ready' ? some(state.tools.length, 'tool') : state.why || STATE[state.state] : ''} onClick={() => go({ page: 'mcp', name: each.name })} /> })}<Row icon="plus" title="Add an MCP server" end={<i />} onClick={() => go({ page: 'mcp' })} /></Group>
    <Group title="Skills" about="A skill is a way to do something, written down once. In any chat, start one from the plus or with a slash.">{skills.map((skill) => <Row key={skill.name} icon="book" title={spoken(skill.name)} about={skill.about} onClick={() => go({ page: 'skill', name: skill.name })} />)}<Row icon="plus" title="Write a new skill" end={<i />} onClick={() => go({ page: 'skill' })} /></Group>
    <Sheet open={open} onClose={() => setOpen(false)} title="Search on the web"><div className="rows">{SEARCH.map((each) => <Row key={each.id} title={each.name} about={each.about} chosen={each.id === config.search} onClick={() => { setOpen(false); void saveConfig({ search: each.id }) }} />)}</div></Sheet>
  </Page>
}

const lines = (map: Record<string, string>, by: string) => Object.entries(map).map(([name, value]) => `${name}${by}${value}`).join('\n')
const mapOf = (text: string, by: string) => Object.fromEntries(text.split('\n').map((line) => { const at = line.indexOf(by); return at > 0 ? [line.slice(0, at).trim(), line.slice(at + by.length).trim()] : ['', ''] }).filter(([name]) => name))
export function McpPage({ name }: { name?: string }) {
  const { config, mcp } = useServer()!
  const saved = config.mcp.find((each) => each.name === name)
  const [now, setNow] = useState<McpServer>(saved ?? { name: '', on: true, command: '', env: {}, url: '', headers: {} })
  const [kind, setKind] = useState<'command' | 'url'>(saved?.url ? 'url' : 'command')
  const [env, setEnv] = useState(lines(now.env, '='))
  const [headers, setHeaders] = useState(lines(now.headers, ': '))
  const [first] = useState(() => JSON.stringify([now, env, headers]))
  const state = mcp.find((each) => each.name === name)
  const leave = useEdits(JSON.stringify([now, env, headers]) !== first)
  const good = /^[\w-]{1,40}$/.test(now.name) && (kind === 'url' ? /^https?:\/\//.test(now.url) : now.command.trim()) && !config.mcp.some((each) => each.name === now.name && each !== saved)
  const save = async () => { const mine = { ...now, env: mapOf(env, '='), headers: mapOf(headers, ':'), ...(kind === 'url' ? { command: '' } : { url: '' }) }; if (await saveConfig({ mcp: saved ? config.mcp.map((each) => (each === saved ? mine : each)) : [...config.mcp, mine] })) { say('Saved'); leave() } }
  return <Page title={saved?.name ?? 'New MCP server'} keys={saved && <Bare icon="trash" label="Delete" onClick={() => void sure({ title: `Delete ${saved.name}?`, yes: 'Delete', danger: true }).then((yes) => { if (yes) { leave(); void saveConfig({ mcp: config.mcp.filter((each) => each !== saved) }) } })} />} foot={<Key wide kind="main" disabled={!good} onClick={() => void save()}>Save</Key>}><div className="stack">
    {state?.state === 'failed' && <p className="feed-note" data-bad="true">{state.why}</p>}
    <Field name="Name" code value={now.name} onChange={(name) => setNow({ ...now, name: name.replace(/\s+/g, '-') })} placeholder="sentry" />
    <Segments label="Where it runs" value={kind} onChange={setKind} all={[{ id: 'command', name: 'On my server' }, { id: 'url', name: 'On the web' }]} />
    {kind === 'command' ? <><Field name="Command" code value={now.command} onChange={(command) => setNow({ ...now, command })} placeholder="npx -y @sentry/mcp-server" about="It runs on your server with your rights, so only use what you trust." /><Area name="Variables" code rows={3} value={env} onChange={setEnv} placeholder="TOKEN=…" about="One on each line. They are kept on your server." /></>
      : <><Field name="Address" code value={now.url} onChange={(url) => setNow({ ...now, url })} placeholder="https://mcp.example.com/mcp" /><Area name="Headers" code rows={3} value={headers} onChange={setHeaders} placeholder="Authorization: Bearer …" about="One on each line." /></>}
    <div className="rows"><Toggle icon="power" title="Use it" on={now.on} onChange={(on) => setNow({ ...now, on })} /></div>
    {!!state?.tools.length && <Group title="What it can do">{state.tools.map((tool) => <Row key={tool} icon="bolt" title={tool.replace(/^.*?__/, '')} />)}</Group>}
  </div></Page>
}

export function SkillPage({ name, project }: { name?: string; project?: Id }) {
  const [now, setNow] = useState({ name: name ?? '', about: '', text: '' })
  const [ready, setReady] = useState(!name)
  const [first, setFirst] = useState(now)
  const [others, setOthers] = useState<string[]>([])
  useEffect(() => { if (!project) void ask<Skill[]>('skills').then((all) => setOthers(all.map((each) => each.name).filter((each) => each !== name)), () => {}) }, [name, project])
  const taken = others.includes(now.name.replace(/^-+|-+$/g, '').slice(0, 40))
  const leave = useEdits(!project && ready && JSON.stringify(now) !== JSON.stringify(first))
  useEffect(() => { if (name) void ask<string>('skill', { name, project }).then((text) => { const found = text.match(/^---\n([\s\S]*?)\n---\n?([\s\S]*)$/); const got = { name, about: found?.[1].match(/^description:\s*(.*)$/m)?.[1] ?? '', text: (found?.[2] ?? text).trim() }; setNow(got); setFirst(got); setReady(true) }, (why: Error) => { say(why.message, true); back() }) }, [name, project])
  const save = async () => { if (await act('skill.save', now) !== undefined) { if (name && name !== now.name) await act('skill.delete', { name }); say('Saved'); leave() } }
  return <Page title={name ? spoken(name) : 'New skill'} about={project && 'It belongs to the project, change it there'} keys={name && !project && <Bare icon="trash" label="Delete" onClick={() => void sure({ title: `Delete ${spoken(name)}?`, yes: 'Delete', danger: true }).then((yes) => { if (yes) { leave(); void act('skill.delete', { name }) } })} />} foot={!project && <Key wide kind="main" disabled={taken || !now.name.trim() || !now.about.trim() || !now.text.trim()} onClick={() => void save()}>Save</Key>}>
    {!ready ? <Waits /> : <div className="stack"><Field name="Name" code readOnly={!!project} value={now.name} onChange={(value) => setNow({ ...now, name: value.toLowerCase().replace(/[^a-z0-9]+/g, '-') })} placeholder="deploy" bad={taken ? 'There is a skill with this name' : undefined} /><Field name="When to use it" readOnly={!!project} value={now.about} onChange={(about) => setNow({ ...now, about })} placeholder="Puts the site online" about="Agents read this to know when it fits." /><Area name="How it is done" readOnly={!!project} rows={14} value={now.text} onChange={(text) => setNow({ ...now, text })} placeholder={'1. Build it with npm run build\n2. Copy dist to /var/www\n3. Open the site and look whether it works'} /></div>}
  </Page>
}

export function GithubPage() {
  const { secrets, config } = useServer()!
  const [folder, setFolder] = useState(config.projects)
  const [token, setToken] = useState('')
  const [me, setMe] = useState<{ name: string; email: string } | null>(null)
  const [saved, setSaved] = useState({ name: '', email: '' })
  useEffect(() => { void ask<{ name: string; email: string }>('git.me').then((got) => { setMe(got); setSaved(got) }, () => {}) }, [])
  return <Page title="GitHub and new projects">
    <div className="stack" style={{ marginBottom: 28 }}><Secret name="Token" value={token} onChange={setToken} placeholder={secrets.github ? 'Kept on your server' : 'github_pat_…'} about="Make one on GitHub under Settings, Developer settings, Fine-grained tokens. Give it Contents: read and write, and Administration if Harnex should make new repositories." />
      <div className="keys keys-two"><Key wide icon="out" onClick={() => native.browse('https://github.com/settings/personal-access-tokens/new')}>Make one</Key><Key wide kind="main" disabled={!token.trim()} onClick={() => void act('secret.set', { name: 'github', value: token }).then((done) => { if (done !== undefined) { setToken(''); say('Saved') } })}>Save</Key></div>
      {secrets.github && <Key wide onClick={() => void sure({ title: 'Delete the token?', text: 'It is deleted from your server. On GitHub it still exists until you delete it there.', yes: 'Delete', danger: true }).then((yes) => yes && void act('secret.set', { name: 'github', value: '' }))}>Delete the token</Key>}</div>
    {me && <div className="stack"><Field name="Your name on commits" value={me.name} onChange={(name) => setMe({ ...me, name })} placeholder="Your name" /><Field name="Your mail on commits" code inputMode="email" value={me.email} onChange={(email) => setMe({ ...me, email })} placeholder="you@example.com" about="Everybody who can see the repository sees both." />{(me.name !== saved.name || me.email !== saved.email) && <Key wide kind="main" disabled={!me.name.trim() || !me.email.includes('@')} onClick={() => void act('git.set_me', me).then((done) => { if (done !== undefined) { setSaved(me); say('Saved') } })}>Save</Key>}</div>}
    <div className="stack" style={{ marginTop: 28 }}><Field name="Where new projects go" code value={folder} onChange={setFolder} about="A folder on your server. Those that are there already stay where they are." />{folder.trim() !== config.projects && <Key wide kind="main" disabled={!folder.trim()} onClick={() => void saveConfig({ projects: folder.trim() }).then((done) => done && say('Saved'))}>Save</Key>}</div>
  </Page>
}

// The phone and the server ----------------------------------------------------------------------

export function PhonePage() {
  const phone = useStore((state) => state.phone)
  const { notify } = phone
  return <Page title="Notifications and lock">
    <Group title="Notifications" about={notify.quiet ? 'While an agent works, Harnex stays connected and you hear at once. Android shows that as a silent notification.' : 'Harnex looks about every 15 minutes whether something happened.'}>
      <Toggle icon="bell" title="Tell me" about={notify.on && !notify.allowed ? 'Android does not allow it yet. Press to ask' : undefined} on={notify.on && notify.allowed} onChange={(on) => native.notify({ on })} />
      {notify.on && notify.allowed && <><Toggle icon="question" title="When an agent asks" on={notify.asks} onChange={(asks) => native.notify({ asks })} /><Toggle icon="check" title="When an agent is done" on={notify.done} onChange={(done) => native.notify({ done })} />{notify.alerts !== undefined && <Toggle icon="server" title="When your server needs you" about="Its disk, its memory, or something that crashed" on={notify.alerts} onChange={(alerts) => native.notify({ alerts })} />}<Toggle icon="link" title="Stay connected" about="Only while an agent works, so you hear at once" on={notify.quiet} onChange={(quiet) => native.notify({ quiet })} /></>}
    </Group>
    <Group title="Lock" about="Whoever holds this phone unlocked could control your server. The lock asks for your finger or your code first."><Toggle icon="lock" title="Lock the app" about={phone.canLock ? undefined : 'Set a screen lock on this phone first'} disabled={!phone.canLock} on={phone.lock} onChange={(on) => native.lock(on)} /></Group>
    <Group title="Screen"><Toggle icon="eye" title="Keep it on while an agent works" on={phone.awake} onChange={(on) => native.awake(on)} /></Group>
  </Page>
}

export function Servers() {
  const phone = useStore((state) => state.phone)
  const { config } = useServer() ?? {}
  const [picked, setPicked] = useState<(typeof phone.servers)[number] | null>(null)
  return <Page title="Servers"><Group about="One is used at a time. Agents on the others go on by themselves.">{phone.servers.map((each) => <Row key={each.id} icon="link" title={each.name} about={`${each.user} at ${each.host}`} chosen={each.id === phone.active} onClick={() => setPicked(each)} />)}<Row icon="plus" title="Add a server" end={<i />} onClick={() => go({ page: 'connect' })} /></Group>
    <Deeds open={!!picked} onClose={() => setPicked(null)} title={picked?.name ?? ''} all={picked ? [
      picked.id !== phone.active && { icon: 'check', name: 'Use this one', run: () => native.open(picked.id) },
      { icon: 'pen', name: 'Rename', run: () => void sure({ title: 'Rename this server', field: { name: 'Name', value: picked.name }, yes: 'Rename' }).then((yes) => { if (yes) { native.change(picked.id, { name: yes.text }); if (picked.id === phone.active && config) void saveConfig({ name: yes.text }) } }) },
      { icon: 'globe', name: 'Change its address', about: 'When the server got another one. It is still recognized by its key', run: () => void sure({ title: 'Address', field: { name: 'Address', value: picked.host, code: true }, yes: 'Change' }).then((yes) => yes && native.change(picked.id, { host: yes.text })) },
      { icon: 'trash', name: 'Take it off this phone', danger: true, run: () => void sure({ title: `Take ${picked.name} off?`, text: 'This phone forgets it and can no longer reach it. The server and your agents stay as they are.', yes: 'Take off', danger: true }).then(async (yes) => { if (!yes) return; if (picked.id === phone.active) { const mine = await ask<Device[]>('devices').then((all) => all.find((device) => device.this), () => undefined); if (mine) await ask('device.remove', { id: mine.id }).catch(() => {}) } native.forget(picked.id) }) },
    ] : []} />
  </Page>
}

interface Shown { code: string; link: string; until: number }
export function Devices() {
  const [all, setAll] = useState<Device[] | null>(null)
  const [code, setCode] = useState<Shown | null>(null)
  const [busy, setBusy] = useState(false)
  const load = () => void ask<Device[]>('devices').then(setAll, (why: Error) => say(why.message, true))
  useEffect(() => { load(); const timer = setInterval(load, 6000); return () => clearInterval(timer) }, [])
  const make = async () => { setBusy(true); const phone = get(); const shown = await act<Shown>('pair.new', { host: phone ? [phone] : [] }); setBusy(false); if (shown) setCode(shown) }
  const saved = useStore((state) => state.phone.servers.find((each) => each.id === state.phone.active)?.host)
  const get = () => saved
  return <Page title="Phones">{!all ? <Waits /> : <Group about="Each phone has a key of its own that never leaves it. Take one off, and it is out at once.">{all.map((device) => <Row key={device.id} icon="phone" title={device.name} about={device.this ? 'This phone' : `Last here ${ago(device.seen) === 'now' ? 'just now' : `${ago(device.seen)} ago`}`} end={device.this ? <i /> : <Bare icon="trash" size={18} label={`Take ${device.name} off`} onClick={() => void sure({ title: `Take ${device.name} off?`, text: 'It can no longer reach this server.', yes: 'Take off', danger: true }).then(async (yes) => { if (yes) { await act('device.remove', { id: device.id }); load() } })} />} />)}</Group>}
    <Key wide icon="plus" busy={busy} onClick={() => void make()}>Add another phone</Key>
    <Sheet open={!!code} onClose={() => setCode(null)} title="Code for another phone">{code && <div className="stack"><p className="soft">Open Harnex there, choose "I have a code" and enter this. It works once, for ten minutes.</p><code className="print">{code.code}</code><div style={{ textAlign: 'center' }}><Copy text={code.code} label="Copy the code" /></div><p className="soft">Whoever has it can control this server, so give it to nobody else.</p></div>}</Sheet>
  </Page>
}

interface Sum { usage: { input: number; output: number; cached: number; written: number }; cost: number; asked: number }
interface Usage { days: (Sum & { day: number })[]; models: Record<string, Sum>; projects: Record<string, Sum>; agents?: Record<string, Sum>; priced: boolean; today: number }
const tokensOf = (sum: Sum) => Object.values(sum.usage).reduce((all, each) => all + (Number(each) || 0), 0)
export function UsagePage() {
  const server = useServer()!, { config, projects } = server
  const [part, setPart] = useState<'used' | 'plans'>('used')
  const [span, setSpan] = useState<'7' | '30' | '90'>('30')
  const [data, setData] = useState<Usage | null>(null)
  useEffect(() => { setData(null); void ask<Usage>('usage', { from: Date.now() - Number(span) * 86_400_000, zone: -new Date().getTimezoneOffset() }).then(setData, (why: Error) => say(why.message, true)) }, [span])
  const sum = data?.days.reduce((all, day) => ({ tokens: all.tokens + tokensOf(day), cost: all.cost + day.cost, asked: all.asked + day.asked }), { tokens: 0, cost: 0, asked: 0 })
  const today = Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000)
  const days = data && Array.from({ length: Math.min(Number(span), 30) }, (_, i) => { const day = data.days.find((each) => each.day === today - (Math.min(Number(span), 30) - 1 - i)); return day ? tokensOf(day) : 0 })
  const list = (all: Record<string, Sum>, name: (id: string) => string) => { const sorted = Object.entries(all).sort((a, b) => tokensOf(b[1]) - tokensOf(a[1])); const most = Math.max(1, ...sorted.map(([, each]) => tokensOf(each))); return <div className="bars">{sorted.slice(0, 8).map(([id, each]) => <div key={id}><span><b>{name(id)}</b><small>{count(tokensOf(each))}{each.cost > 0 && `, ${money(each.cost)}`}</small></span><Meter value={tokensOf(each) / most} dots={32} /></div>)}</div> }
  return <Page title="Usage and plans" flat><div className="part-tabs"><Segments label="What to show" value={part} onChange={setPart} all={[{ id: 'used', name: 'What was used' }, { id: 'plans', name: 'What is left' }]} /></div>{part === 'plans' ? <div className="scroll"><Plans /></div> : <><div className="part-tabs"><Segments label="How far back" value={span} onChange={setSpan} all={[{ id: '7', name: 'Week' }, { id: '30', name: 'Month' }, { id: '90', name: 'Three months' }]} /></div><div className="scroll">
    {!data ? <Waits /> : !sum!.asked ? <None icon="chart" title="Nothing used yet" /> : <>
      <div className="fact" style={{ marginBottom: 24 }}><div><small>Tokens</small><b>{count(sum!.tokens)}</b></div><div><small>Cost</small><b>{data.priced ? money(sum!.cost) : sum!.cost ? `over ${money(sum!.cost)}` : 'Not known'}</b></div><div><small>Asked the model</small><b>{count(sum!.asked)} times</b></div><div><small>Today</small><b>{count(data.today)}{config.most_tokens > 0 && <small> of {count(config.most_tokens)}</small>}</b></div></div>
      <Bars values={days!} today={today} />
      {data.agents && <section className="group"><h2>Agents</h2><div className="bars">{Object.entries(data.agents).sort((a, b) => tokensOf(b[1]) - tokensOf(a[1])).map(([id, each]) => { const who = id ? whoOf(server, id) : HARNEX, most = Math.max(1, ...Object.values(data.agents!).map(tokensOf)); return <div key={id}><span><b className="with-mark"><Mark icon={who.icon} name={who.name} size={18} />{who.name}</b><small>{tokensOf(each) ? count(tokensOf(each)) : some(each.asked, 'turn')}{each.cost > 0 && `, ${money(each.cost)}`}</small></span><Meter value={tokensOf(each) / most} dots={32} /></div> })}</div></section>}
      <Group title="Models">{list(data.models, (id) => id.split('/').pop()!)}</Group><Group title="Projects">{list(data.projects, (id) => id ? projects.find((project) => project.id === id)?.name ?? 'Removed project' : 'No project')}</Group>
      {!data.priced && <p className="about">For some models no price is known, so their cost is not in it. Set it under Endpoints and models. What a plan pays for shows no cost, and some agents do not tell how many tokens they used.</p>}
    </>}
  </div></>}</Page>
}

/** What is left of each plan. Only what the agent itself says is shown, and never a guess. */
function Plans() {
  const server = useServer()!
  const mine = server.agents.filter((agent) => agent.state === 'ready' && agent.hired.way === 'account' && agent.signs)
  const [busy, setBusy] = useState(false)
  const load = async (again: boolean) => { setBusy(true); for (const agent of mine) await ask('agent.plan', { id: agent.id, again }, 100_000).catch(() => {}); setBusy(false) }
  useEffect(() => { void load(false) }, [])
  if (!mine.length) return <None icon="user" title="No plan connected" keys={<Key kind="main" onClick={() => go({ page: 'agents' })}>Sign in to an agent</Key>}>When you sign in to Claude Code, Codex or Grok with your plan, what is left of it shows here.</None>
  const tells = mine.filter((agent) => agent.plan?.limits?.length || !agent.plan), quiet = mine.filter((agent) => agent.plan && !agent.plan.limits?.length)
  return <>
    {tells.map((agent) => <section key={agent.id} className="group"><h2 className="with-mark"><Mark icon={agent.icon} name={agent.name} size={18} />{agent.name}</h2><div className="card">{whosePlan(agent) && <p className="soft" style={{ marginBottom: 14 }}>{whosePlan(agent)}</p>}{agent.plan?.limits ? <><Limits limits={agent.plan.limits} /><small className="soft">Asked {ago(agent.plan.at) === 'now' ? 'just now' : `${ago(agent.plan.at)} ago`}</small></> : <Waits label="Asking it" />}</div></section>)}
    {quiet.length > 0 && <Group title="Do not tell what is left" about="When one of these reaches a limit, the chat says so and goes on when there is room again.">{quiet.map((agent) => <Row key={agent.id} mark={<Mark icon={agent.icon} name={agent.name} size={22} />} title={agent.name} about={agent.account?.plan || agent.account?.who || 'Connected'} />)}</Group>}
    <Key wide icon="reload" busy={busy} onClick={() => void load(true)}>Ask again</Key>
    <p className="about">The numbers come from the agents themselves, for the account they are signed in to on your server. When several limits are shown, the lowest one stops the work first.</p>
  </>
}
function Bars({ values, today }: { values: number[]; today: number }) {
  const [at, setAt] = useState(values.length - 1)
  const most = Math.max(1, ...values), rows = 9
  const name = (i: number) => new Date((today - (values.length - 1 - i)) * 86_400_000).toLocaleDateString(undefined, { day: 'numeric', month: 'short', timeZone: 'UTC' })
  // A finger over the dots picks the day under it.
  const pick = (event: React.PointerEvent<HTMLElement>) => { const box = event.currentTarget.getBoundingClientRect(); setAt(Math.min(values.length - 1, Math.max(0, Math.floor(((event.clientX - box.left) / box.width) * values.length)))) }
  return <section className="group"><h2>{name(at)}: {count(values[at])} tokens</h2><div className="bars" role="slider" tabIndex={0} aria-label="Day" aria-valuemin={0} aria-valuemax={values.length - 1} aria-valuenow={at} aria-valuetext={`${name(at)}, ${count(values[at])} tokens`} style={{ display: 'flex', gap: 2, alignItems: 'flex-end', touchAction: 'pan-y' }}
    onPointerDown={pick} onPointerMove={(event) => event.buttons && pick(event)} onKeyDown={(event) => { const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[event.key]; if (step) { event.preventDefault(); setAt(Math.min(values.length - 1, Math.max(0, at + step))) } }}>{values.map((value, i) => <span key={i} style={{ flex: 1, display: 'grid', gridTemplateColumns: 'minmax(0, 1fr)', gap: 3, justifyItems: 'center', padding: '2px 0' }}>{Array.from({ length: rows }, (_, row) => { const on = value > 0 && rows - row <= Math.max(1, Math.round((value / most) * rows)); return <i key={row} style={{ width: 'min(100%, 9px)', aspectRatio: 1, borderRadius: '50%', cornerShape: 'round', background: on ? (i === at ? '#fff' : '#8f8f8f') : i === at ? '#4a4a4a' : '#2b2b2b' } as CSSProperties} /> })}</span>)}</div></section>
}

export function AboutPage() {
  const phone = useStore((state) => state.phone)
  const server = useServer()
  return <Page title="About"><section className="agent-top"><img src={new URL('../icon.svg', import.meta.url).href} width="84" height="84" alt="" /><h2>Harnex</h2><p>Your coding agents, on your own server</p></section><Group title="Versions"><Row title="This app" end={<span className="row-end">{phone.version}</span>} /><Row title="On your server" end={<span className="row-end">{server?.version}</span>} />{Object.entries(phone.carries.sizes).map(([arch, bytes]) => <Row key={arch} title={`Program for ${arch === 'aarch64' ? 'Arm' : 'Intel and AMD'}`} about="Comes with the app" end={<span className="row-end">{size(bytes)}</span>} />)}</Group>
    <Group title="Where things are" about="Harnex has no server of its own. Your phone talks to your server, and your server talks to the endpoints you added and the agents you signed in to. Nobody else is in between."><Row icon="folder" title="Settings and chats" about="~/.harnex on your server" /><Row icon="lock" title="Your keys" about="On your server, readable only by your user" /><Row icon="phone" title="The key of this phone" about="In its secure hardware, it never leaves it" /></Group>
    <Group title="Made with"><Row title="Icons" about="Reicon, reicon.dev" /><Row title="Letters" about="Onest and Geist Mono, SIL Open Font License" /><Row title="Logos of the agents" about="LobeHub icons, MIT. The marks belong to their owners" /><Row title="Everything else" about="The licenses of all parts" onClick={() => go({ page: 'licenses' })} /></Group></Page>
}

export function LicensesPage() {
  const [text, setText] = useState('')
  useEffect(() => { void fetch('./licenses.txt').then((got) => (got.ok ? got.text() : '')).then((all) => setText(all || 'They are in LICENSES.txt, next to the source.'), () => setText('They are in LICENSES.txt, next to the source.')) }, [])
  return <Page title="Licenses">{text ? <pre className="select" style={{ margin: 0, color: 'var(--soft)', fontSize: 12, lineHeight: 1.5, whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{text}</pre> : <Waits />}</Page>
}
