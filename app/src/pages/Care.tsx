/** Looking after the server: when it says something by itself, and how it gets newer. */
import { useEffect, useState } from 'react'
import { Icon } from '../icons'
import { native } from '../native'
import { go } from '../nav'
import { Bare, Group, Key, Meter, Page, Row, Segments, Sheet, sure, Toggle } from '../parts/Ui'
import { Behind, useBehind, useUpdate } from '../parts/Work'
import { act, ask, isOld, saveConfig, useOn, useServer, useStore } from '../store'
import type { Config, Service, Update } from '../types'
import { when } from '../words'
import { NEW } from '../new'

export function AlertsPage() {
  const server = useServer()!
  const phone = useStore((state) => state.phone)
  const [open, setOpen] = useState(false)
  const [all, setAll] = useState<Service[] | null>(null)
  const [find, setFind] = useState('')
  useEffect(() => { if (open && !all) void ask<Service[]>('services').then(setAll, () => setAll([])) }, [open])
  if (isOld(server)) return <Page title="Alerts"><Behind /></Page>
  const { alerts } = server.config
  const save = (change: Partial<Config['alerts']>) => void saveConfig({ alerts: { ...alerts, ...change } })
  const level = (name: string, value: number, steps: number[], set: (value: number) => void) => <section className="group"><h2>{name}</h2><Segments label={name} value={`${value}`} onChange={(next) => set(Number(next))} all={[...(value && !steps.includes(value) ? [value, ...steps].sort((a, b) => a - b) : steps).map((each) => ({ id: `${each}`, name: `${each}%` })), { id: '0', name: 'Never' }]} /></section>
  const short = (name: string) => name.replace(/\.service$/, '')
  return <Page title="Alerts">
    {(!phone.notify.on || !phone.notify.allowed) && phone.android && <section className="advice"><b>This phone does not show notifications</b><p>Without them, alerts only wait inside the app.</p><Key kind="main" onClick={() => go({ page: 'phone' })}>Turn them on</Key></section>}
    <Group about="Your server looks at itself every 20 seconds. The phone hears of it at once while it is connected, and otherwise within about 15 minutes."><Toggle icon="bell" title="Tell me when something is wrong" on={alerts.on} onChange={(on) => save({ on })} /></Group>
    {alerts.on && <>
      {level('When the disk is this full', alerts.disk, [80, 90, 95], (disk) => save({ disk }))}
      {level('When memory is this full for a minute', alerts.memory, [80, 92, 97], (memory) => save({ memory }))}
      <Group title="Programs" about="At most three times in ten minutes. Something that ended right after its start has a mistake in it, so it is not started again."><Toggle icon="alert" title="When something crashes" about="Programs you or agents run here, and services of the system" on={alerts.crashes} onChange={(crashes) => save({ crashes })} /><Toggle icon="repeat" title="Start it again" about="Programs that you or agents keep running here" on={alerts.restart} onChange={(restart) => save({ restart })} /></Group>
      <Group title="Services to keep running" about="These are started again too when they fail, like nginx or docker.">{alerts.services.map((name) => <Row key={name} icon="sliders" title={short(name)} end={<Bare icon="close" size={16} label={`Leave ${short(name)} out`} onClick={() => save({ services: alerts.services.filter((each) => each !== name) })} />} />)}<Row icon="plus" title="Choose a service" end={<i />} onClick={() => setOpen(true)} /></Group>
    </>}
    <Sheet open={open} onClose={() => setOpen(false)} title="Services" tall><label className="find"><Icon name="search" size={18} /><span className="sr">Find a service</span><input value={find} placeholder="Find" autoCapitalize="none" onChange={(event) => setFind(event.target.value)} /></label>{!all ? <div className="waits"><i className="turn" /></div> : <div className="rows">{all.filter((each) => `${each.name} ${each.about}`.toLowerCase().includes(find.toLowerCase()) && (find || each.state === 'active')).slice(0, 80).map((each) => { const on = alerts.services.includes(each.name); return <Row key={each.name} title={short(each.name)} about={each.about} chosen={on} onClick={() => save({ services: on ? alerts.services.filter((name) => name !== each.name) : [...alerts.services, each.name] })} /> })}</div>}</Sheet>
  </Page>
}

const HOW: Record<Update['state'], string> = { trying: 'It just started', good: 'It works', back: 'It did not work, so the version before came back' }
export function UpdatesPage() {
  const server = useServer()!
  const on = useOn()
  const phone = useStore((state) => state.phone)
  const behind = useBehind()
  const { at, run, able, version } = useUpdate()
  const [before, setBefore] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const old = isOld(server)
  useEffect(() => { if (!old) void ask<{ before: string | null }>('updates').then((got) => setBefore(got.before), () => {}) }, [old, server.version, server.updates.length])
  const news = NEW.filter((each) => each.version.localeCompare(server.version, undefined, { numeric: true }) > 0 && each.version.localeCompare(phone.carries.version, undefined, { numeric: true }) <= 0)
  const past = [...server.updates].reverse()
  const working = server.chats.filter((chat) => chat.mood === 'working').length
  const older = behind && phone.carries.version.localeCompare(server.version, undefined, { numeric: true }) < 0
  const goBack = () => void sure({ title: `Go back to ${before}?`, text: 'Your chats and settings stay. What only the newer version knows is not used until you update again.', yes: 'Go back' }).then(async (yes) => { if (!yes) return; setBusy(true); await act('server.back', {}, 90_000); setBusy(false) })
  return <Page title="Updates" foot={behind && !older && able && <Key wide kind="main" icon="upload" busy={at >= 0} disabled={!on} onClick={() => void run()}>{at < 0 ? `Update to ${version}` : at < 1 ? `Sending it, ${Math.round(at * 100)}%` : 'Your server tries it'}</Key>}>
    <section className="agent-top"><img src={new URL('../icon.svg', import.meta.url).href} width="64" height="64" alt="" /><h2>{behind ? older ? 'Your server is newer than the app' : `Version ${version} is ready` : 'Everything is up to date'}</h2><p>The app is {phone.version}, your server is {server.version}</p></section>
    {at >= 0 && <div className="card" style={{ marginBottom: 24 }}><Meter value={at} dots={40} color="#7be08f" /><p className="soft" style={{ marginTop: 12 }}>{at < 1 ? 'Keep the app open until it is there.' : 'The new one runs beside the old one first. Only when it answers does it take over.'}</p></div>}
    {behind && !older && at < 0 && <p className="about" style={{ padding: '0 6px 22px' }}>{working ? `${working} at work now. They stop for a moment and go on afterwards. ` : ''}The app brings the program along, so nothing is downloaded. If it does not start on your server, the old one stays.</p>}
    {older && <p className="about" style={{ padding: '0 6px 22px' }}>Get the newest app for this phone, so that the two fit together.</p>}
    {behind && !older && news.map((each) => <Group key={each.version} title={`New in ${each.version}`}>{each.what.map(([name, about]) => <Row key={name} title={name} about={about} />)}</Group>)}
    {!old && past.length > 0 && <Group title="Before">{past.slice(0, 8).map((each) => <Row key={each.at} icon={each.state === 'back' ? 'alert' : each.state === 'good' ? 'check' : 'timer'} color={each.state === 'back' ? 'var(--warn)' : undefined} title={`${each.from} to ${each.to}`} about={`${when(each.at)}. ${HOW[each.state]}`} />)}</Group>}
    {before && before !== server.version && <Key wide icon="reset" busy={busy} disabled={at >= 0} onClick={goBack}>Go back to {before}</Key>}
    <div style={{ height: 24 }} />
    <Group title="Also on your server"><Row icon="team" title="Versions of your agents" about="Claude Code, Codex and the others" onClick={() => { native.buzz('tick'); go({ page: 'agents' }) }} /></Group>
  </Page>
}
