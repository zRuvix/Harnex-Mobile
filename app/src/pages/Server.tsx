import { useCallback, useEffect, useRef, useState } from 'react'
import { Icon } from '../icons'
import { native } from '../native'
import { back, go } from '../nav'
import { Bare, Deeds, Dots, Group, Key, Meter, None, Page, Row, Segments, sure, Waits } from '../parts/Ui'
import { useBehind } from '../parts/Work'
import { act, ask, get, isOld, look, say, set, useServer, useStore } from '../store'
import type { Host, Now, Port, Process, Service } from '../types'
import { short, size, some, upFor } from '../words'

/** The numbers, for as long as somebody looks at them. */
export function useHost() {
  useEffect(() => { void ask<{ state: Host; history: Now[] }>('server').then(({ state, history }) => set({ host: state, history: [...history, ...get().history.filter((now) => now.at > (history.at(-1)?.at ?? 0))] }), () => {}); return look('host') }, [])
  return useStore((state) => state.host)
}

export async function restartServer() {
  if (!(await sure({ title: 'Restart the whole server?', text: 'Everything on it stops for a minute or two. Agents that were at work go on by themselves afterwards.', yes: 'Restart', danger: true }))) return
  if (await act('server.reboot') !== undefined) say('It restarts now')
}

export default function Server() {
  const server = useServer()!
  const host = useHost()
  const behind = useBehind()
  const history = useStore((state) => state.history)
  const phone = useStore((state) => state.phone)
  const [more, setMore] = useState(false)
  const [swapping, setSwapping] = useState(false)
  const tight = host && host.memory_all < 2_500_000_000 && host.swap_all < 1_000_000_000
  const recent = history.slice(-60)
  const net = Math.max(50_000, ...recent.map((now) => Math.max(now.down, now.up)))
  const saved = phone.servers.find((each) => each.id === phone.active)
  return <>
    <header className="top"><h1>{server.config.name || saved?.name || server.about.host}</h1><Bare icon="more" label="More for this server" onClick={() => setMore(true)} /></header>
    <div className="scroll">
      <nav className="quick" aria-label="On this server"><button type="button" onClick={() => go({ page: 'terminal' })}><Icon name="terminal" size={24} />Terminal</button><button type="button" onClick={() => go({ page: 'folder', path: '/', start: '~' })}><Icon name="folder" size={24} />Files</button><button type="button" onClick={() => go({ page: 'log', name: '' })}><Icon name="list" size={24} />Logs</button><button type="button" onClick={() => go({ page: 'services' })}><Icon name="sliders" size={24} />Services</button></nav>
      {tight && <section className="advice"><b>This server is short of memory</b><p>It has {size(host.memory_all)} and no swap. Large builds could be ended halfway. Two gigabytes of swap on the disk prevent that.</p><Key kind="main" busy={swapping} onClick={() => { setSwapping(true); void act('server.swap', { gb: 2 }, 600_000).then((done) => { setSwapping(false); if (done !== undefined) say('Swap is on') }) }}>{swapping ? 'Making it' : 'Add swap'}</Key></section>}
      {!host ? <Waits /> : <div className="gauges">
        <div className="gauge"><div><small>Processor</small><b>{Math.round(host.now.cpu)}<em>%</em></b></div><Dots values={recent.map((now) => now.cpu)} most={100} color="#7cc0ff" label={`Processor at ${Math.round(host.now.cpu)} percent`} /></div>
        <div className="gauge"><div><small>Memory</small><b>{size(host.now.memory).split(' ')[0]}<em> of {size(host.memory_all)}</em></b></div><Dots values={recent.map((now) => now.memory)} most={host.memory_all} color="#7be08f" label={`${size(host.now.memory)} of ${size(host.memory_all)} memory in use`} /></div>
        <div className="gauge"><div><small>Network, in and out</small><b style={{ fontSize: 18 }}>{size(host.now.down)}<em>/s</em> · {size(host.now.up)}<em>/s</em></b></div><Dots values={recent.map((now) => now.down + now.up)} most={net} color="#c9a2ff" label="Network lately" /></div>
        <div className="gauge"><div><small>Disk</small><b>{Math.round((host.disk / host.disk_all) * 100)}<em>% of {size(host.disk_all)}</em></b></div><Meter value={host.disk / host.disk_all} dots={36} color={host.disk / host.disk_all > 0.9 ? 'var(--warn)' : '#ffd84d'} /></div>
      </div>}
      {host && <Group><Row icon="speed" title="Processes" about={`${host.processes} running. ${host.top[0] ? `${host.top[0].name} takes the most` : ''}`} onClick={() => go({ page: 'processes' })} /><Row icon="globe" title="Open ports" about="What listens here, and a way to look at it" onClick={() => go({ page: 'ports' })} />{host.swap_all > 0 && <Row icon="disk" title="Swap" end={<span className="row-end">{size(host.swap)} of {size(host.swap_all)}</span>} />}</Group>}
      <Group title="Kept in order"><Row icon="bell" title="Alerts" about={isOld(server) ? 'Update the server first' : server.config.alerts.on ? 'Disk, memory and crashes' : 'Off'} onClick={() => go({ page: 'alerts' })} /><Row icon="upload" title="Updates" about={behind ? `Harnex ${server.version}, another one is waiting` : `Harnex ${server.version}`} onClick={() => go({ page: 'updates' })} /></Group>
      <Group title="Who comes in"><Row icon="phone" title="Phones" about="Which ones may control this server" onClick={() => go({ page: 'devices' })} /><Row icon="link" title="Servers" about={phone.servers.length > 1 ? `${phone.servers.length} on this phone. Switch, rename or add one` : 'Rename this one or add another'} onClick={() => go({ page: 'servers' })} /></Group>
      <Group title="About it"><Row title="System" end={<span className="row-end">{server.about.system}</span>} /><Row title="Processor" about={`${server.about.cpu}, ${some(server.about.cores, 'core')}, ${server.about.arch === 'aarch64' ? 'Arm' : server.about.arch}`} />{host && <Row title="Running for" end={<span className="row-end">{upFor(host.up_for)}</span>} />}{host && <Row title="Load" end={<span className="row-end">{host.load.map((load) => load.toFixed(2)).join('  ')}</span>} />}<Row title="Address" end={<span className="row-end select">{saved?.host}</span>} /><Row title="User" end={<span className="row-end">{server.about.user}</span>} /></Group>
    </div>
    <Deeds open={more} onClose={() => setMore(false)} title="This server" all={[{ icon: 'reload', name: 'Restart Harnex', about: 'Only its own program, a few seconds', run: () => void act('server.restart').then((done) => done !== undefined && say('Harnex restarts')) }, { icon: 'power', name: 'Restart the server', danger: true, run: () => void restartServer() }]} />
  </>
}

export function Processes() {
  const host = useHost()
  const [by, setBy] = useState<'cpu' | 'memory'>('cpu')
  const [picked, setPicked] = useState<Process | null>(null)
  const end = (process: Process, hard: boolean) => void sure({ title: `End ${process.name}?`, text: hard ? 'It ends at once and cannot save anything.' : 'It is asked to end by itself.', yes: 'End it', danger: true }).then(async (yes) => { if (yes && await act('server.end', { pid: process.pid, hard }) !== undefined) say('Ended') })
  return <Page title="Processes" about={host && `${host.processes} running`} flat><div className="part-tabs"><Segments label="Sort by" value={by} onChange={setBy} all={[{ id: 'cpu', name: 'Processor' }, { id: 'memory', name: 'Memory' }]} /></div>
    <div className="scroll">{!host ? <Waits /> : <div className="rows">{[...host.top].sort((a, b) => b[by] - a[by]).slice(0, 24).map((process) => <Row key={process.pid} title={process.name} about={<span className="one-line">{process.user}, {process.command || process.pid}</span>} end={<span className="row-end">{by === 'cpu' ? `${process.cpu.toFixed(process.cpu < 10 ? 1 : 0)}%` : size(process.memory)}</span>} onClick={() => setPicked(process)} />)}</div>}</div>
    <Deeds open={!!picked} onClose={() => setPicked(null)} title={picked ? `${picked.name}, ${picked.pid}` : ''} all={picked ? [{ icon: 'copy', name: 'Copy its command', about: picked.command.slice(0, 140), run: () => { native.copy(picked.command); say('Copied') } }, { icon: 'stop', name: 'End it', danger: true, run: () => end(picked, false) }, { icon: 'close', name: 'End it at once', about: 'When it does not listen', danger: true, run: () => end(picked, true) }] : []} />
  </Page>
}

export function Ports() {
  const [ports, setPorts] = useState<Port[] | null>(null)
  const load = useCallback(() => ask<Port[]>('server.ports').then(setPorts, (why: Error) => { setPorts([]); say(why.message, true) }), [])
  useEffect(() => { void load(); const timer = setInterval(() => void load(), 5000); return () => clearInterval(timer) }, [load])
  const other = async () => { const yes = await sure({ title: 'Open a port', field: { name: 'Port', hint: '3000', code: true }, yes: 'Open' }); const port = Number(yes?.text); if (yes && port > 0 && port < 65536) native.preview(port); else if (yes) say('A port is a number up to 65535', true) }
  return <Page title="Open ports" keys={<Bare icon="plus" label="Another port" onClick={() => void other()} />}>{!ports ? <Waits /> : !ports.length ? <None icon="globe" title="Nothing listens here" /> : <Group about="Opening one brings it to this phone through the connection. Nobody else gets to see it that way.">{ports.map((port) => <Row key={port.port} icon="globe" title={`${port.port}${port.name ? `, ${port.name}` : ''}`} about={port.open ? 'From outside too, if the firewall lets it through' : 'Only on the server itself'} onClick={() => native.preview(port.port, '/', port.name)} />)}</Group>}</Page>
}

const COLOR: Record<string, string> = { active: 'var(--good)', failed: 'var(--warn)' }
export function Services() {
  const [all, setAll] = useState<Service[] | null>(null)
  const [bad, setBad] = useState('')
  const [find, setFind] = useState('')
  const [picked, setPicked] = useState<Service | null>(null)
  const load = useCallback(() => ask<Service[]>('services').then(setAll, (why: Error) => { setAll([]); setBad(why.message) }), [])
  useEffect(() => { void load() }, [load])
  const run = async (what: string, name: string, done: string) => { if (await act('service.act', { name, what }, 120_000) !== undefined) { native.buzz('yes'); say(done) } void load() }
  const shown = all?.filter((each) => (find ? `${each.name} ${each.about}`.toLowerCase().includes(find.toLowerCase()) : each.state !== 'inactive' || each.starts))
  const name = (service: Service) => service.name.replace(/\.service$/, '')
  return <Page title="Services" about="What the server keeps running">
    {bad ? <None icon="sliders" title="No services">{bad}</None> : !all ? <Waits /> : <><label className="find"><Icon name="search" size={18} /><span className="sr">Find a service</span><input value={find} placeholder="Find" autoCapitalize="none" onChange={(event) => setFind(event.target.value)} /></label>
      <div className="rows">{shown!.map((service) => <Row key={service.name} icon={service.state === 'failed' ? 'alert' : service.state === 'active' ? 'play' : 'stop'} color={COLOR[service.state]} title={name(service)} about={service.about} end={<span className="row-end">{service.detail}</span>} onClick={() => setPicked(service)} />)}{!shown!.length && <Row title="Nothing like that" />}</div></>}
    <Deeds open={!!picked} onClose={() => setPicked(null)} title={picked ? name(picked) : ''} all={picked ? [
      { icon: 'list', name: 'Its log', run: () => go({ page: 'log', name: picked.name }) },
      { icon: 'reload', name: 'Restart', run: () => void run('restart', picked.name, 'Restarted') },
      picked.state === 'active' ? { icon: 'stop', name: 'Stop', danger: true, run: () => void sure({ title: `Stop ${name(picked)}?`, text: 'What depends on it stops working until it is started again.', yes: 'Stop', danger: true }).then((yes) => yes && void run('stop', picked.name, 'Stopped')) } : { icon: 'play', name: 'Start', run: () => void run('start', picked.name, 'Started') },
      picked.starts ? { icon: 'close', name: 'Do not start with the server', run: () => void run('disable', picked.name, 'It does not start by itself any more') } : { icon: 'power', name: 'Start with the server', run: () => void run('enable', picked.name, 'It starts with the server') },
    ] : []} />
  </Page>
}

/** Stays at the end unless somebody scrolled up. */
function useTail(deps: unknown[]) {
  const box = useRef<HTMLDivElement>(null)
  const sticks = useRef(true)
  useEffect(() => { const element = box.current; if (element && sticks.current) element.scrollTop = element.scrollHeight }, deps)
  return { box, onScroll: () => { const element = box.current!; sticks.current = element.scrollHeight - element.scrollTop - element.clientHeight < 60 } }
}

export function LogPage({ name }: { name: string }) {
  const [lines, setLines] = useState<string[]>([])
  const [ready, setReady] = useState(false)
  const [find, setFind] = useState('')
  const [bad, setBad] = useState(false)
  useEffect(() => look<null, { lines: string[] }>(`log:${name}`, () => { setLines([]); setReady(true) }, ({ lines }) => setLines((now) => [...now, ...lines].slice(-3000))), [name])
  const looks = (line: string) => /\b(error|fail(ed|ure)?|fatal|panic|critical|denied|segfault)\b/i.test(line)
  const shown = lines.filter((line) => (!find || line.toLowerCase().includes(find.toLowerCase())) && (!bad || looks(line)))
  const { box, onScroll } = useTail([shown.length])
  return <Page title={name ? name.replace(/\.service$/, '') : 'Logs'} about={name ? 'Its log, as it is written' : 'Everything the server writes'} flat keys={<><Bare icon="alert" label="Only what looks like a problem" pressed={bad} onClick={() => setBad(!bad)} /><Bare icon="copy" label="Copy" onClick={() => { native.copy(shown.join('\n')); say('Copied') }} /></>}>
    <div style={{ padding: '0 14px' }}><label className="find" style={{ marginBottom: 8 }}><Icon name="search" size={18} /><span className="sr">Find in the log</span><input value={find} placeholder="Find" autoCapitalize="none" onChange={(event) => setFind(event.target.value)} /></label></div>
    {!ready && !lines.length ? <Waits /> : !shown.length ? <None icon="list" title={lines.length ? 'Nothing like that' : 'Nothing written yet'} /> : <div className="log" ref={box} onScroll={onScroll} role="log">{shown.slice(-1500).map((line, i) => { const at = line.match(/^(\S+T\S+)\s+\S+\s+(.*)$/s); return <p key={i} data-bad={looks(line)}>{at ? <><time>{new Date(at[1]).toLocaleTimeString([], { hour12: false })}</time> {at[2]}</> : line}</p> })}</div>}
  </Page>
}

export function AppPage({ id }: { id: string }) {
  const app = useServer()!.apps.find((each) => each.id === id)
  const [text, setText] = useState('')
  const [ports, setPorts] = useState<number[]>([])
  useEffect(() => look<string, { text: string }>(`app:${id}`, setText, ({ text }) => setText((now) => (now + text).slice(-200_000))), [id])
  useEffect(() => { const load = () => void ask<Port[]>('server.ports').then((all) => { const named = [...text.matchAll(/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})/g)].map((found) => Number(found[1])); setPorts([...new Set(all.map((port) => port.port).filter((port) => named.includes(port) || all.some((each) => each.port === port && each.pid === app?.pid)))]) }, () => {}); load(); const timer = setTimeout(load, 2500); return () => clearTimeout(timer) }, [text.length > 0, app?.pid])
  const { box, onScroll } = useTail([text])
  if (!app) return <Page title="Program"><None icon="play" title="This program is gone" /></Page>
  return <Page title={app.name} about={app.running ? 'Running' : `Ended${app.code ? ` with ${app.code}` : ''}`} flat keys={<Bare icon="copy" label="Copy what it wrote" onClick={() => { native.copy(text); say('Copied') }} />}
    foot={<div className="stack" style={{ gap: 8 }}>{app.running && ports.map((port) => <Key key={port} wide kind="main" icon="globe" onClick={() => native.preview(port, '/', app.name)}>Open port {port}</Key>)}<div className="keys keys-two"><Key wide icon="reload" onClick={() => void act('app.restart', { id })}>Restart</Key>{app.running ? <Key wide icon="stop" onClick={() => void act('app.stop', { id })}>Stop</Key> : <Key wide icon="trash" onClick={() => { back(); void act('app.forget', { id }) }}>Take away</Key>}</div></div>}>
    <p className="about" style={{ padding: '0 16px 8px' }}><span className="code">{app.command}</span><br />in {short(app.folder)}</p>
    {text ? <div className="log" ref={box} onScroll={onScroll} role="log" style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{text}</div> : <None icon="list" title="It wrote nothing yet" />}
  </Page>
}
