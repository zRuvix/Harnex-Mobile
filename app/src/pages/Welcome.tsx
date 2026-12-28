/** The first steps: how the phone and the server get to know each other. */
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../icons'
import { hear, native } from '../native'
import { back, cover, home } from '../nav'
import { Area, Field, Group, Key, Page, Row, Secret, Segments } from '../parts/Ui'
import { Copy } from '../parts/Words'
import { say, useStore } from '../store'
import mark from '../icon.svg'

export type SetupStep = { step: 'names'; all: string[] } | { step: 'at'; at: number } | { step: 'part'; done: number } | { step: 'trust'; fingerprint: string; kind: string } | { step: 'done'; name: string } | { step: 'failed'; why: string }

/** Dots, and a wave that goes through them where the two ends meet. */
function Ground() {
  const canvas = useRef<HTMLCanvasElement>(null)
  useLayoutEffect(() => {
    const element = canvas.current!, context = element.getContext('2d')!
    let frame = 0
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    const draw = (time: number) => {
      const scale = Math.min(devicePixelRatio, 2), width = element.clientWidth, height = element.clientHeight
      if (element.width !== Math.round(width * scale)) { element.width = Math.round(width * scale); element.height = Math.round(height * scale) }
      context.setTransform(scale, 0, 0, scale, 0, 0)
      context.clearRect(0, 0, width, height)
      const gap = Math.min(21, width / 19), columns = Math.floor(width / gap), rows = Math.ceil(height / gap), side = (width - (columns - 1) * gap) / 2
      // On the ground of dots: a phone, a server, and what goes from one to the other.
      const middle = Math.floor(columns / 2), top = Math.max(3, Math.round((height * 0.22) / gap)), wire = 5, run = still ? 1 : (time / 95) % (wire * 2 + 6)
      for (let row = 0; row < rows; row++) for (let column = 0; column < columns; column++) {
        const x = column - middle, y = row - top
        const onPhone = x >= -7 && x <= -4 && y >= -3 && y <= 3 && (x === -7 || x === -4 || y === -3 || y === 3)
        const onServer = x >= 3 && x <= 7 && y >= -3 && y <= 3 && y % 3 === 0
        const onWire = y === 0 && x > -4 && x < 3
        let size = 1.1, light = 0.17
        if (onPhone) { size = 3.6; light = 1 }
        if (onServer) { const blinks = x === 7; size = 4; light = blinks ? 0.35 + 0.65 * Math.abs(Math.sin(time / 420 + y)) : 1 }
        if (onWire) { const at = x + 3, there = Math.max(0, 1 - Math.abs(run - at) / 2), back = Math.max(0, 1 - Math.abs(wire * 2 + 5 - run - at) / 2), on = Math.max(there, run > wire + 3 ? back : 0); size = 1.6 + on * 2.6; light = 0.4 + on * 0.6 }
        if (y > 10 && !onPhone) light *= Math.max(0.25, 1 - (y - 10) / 14)
        context.fillStyle = `rgb(255 255 255 / ${light})`
        context.beginPath(); context.arc(side + column * gap, row * gap + gap / 2, size, 0, 7); context.fill()
      }
      if (!still) frame = requestAnimationFrame(draw)
    }
    frame = requestAnimationFrame(draw)
    return () => cancelAnimationFrame(frame)
  }, [])
  return <canvas ref={canvas} aria-hidden="true" />
}

export function Welcome({ code }: { code?: string }) {
  const [way, setWay] = useState<'' | 'code' | 'setup'>(code ? 'code' : '')
  if (way) return <Connect first={way} code={code} onBack={() => setWay('')} />
  return <main className="welcome"><Ground /><div className="welcome-in"><img className="welcome-mark" src={mark} alt="Harnex" width={56} height={56} /><h1>Your server builds. Your phone decides.</h1><p>Coding agents work on your own server, day and night. You lead them from here.</p><Key wide kind="main" icon="rocket" onClick={() => setWay('setup')}>Set up my server</Key><Key wide icon="key" onClick={() => setWay('code')}>I have a code</Key></div></main>
}

const clean = (text: string) => text.replace(/^.*harnex:\/\/pair\//s, '').replace(/[^0-9a-z]/gi, '').toUpperCase()
export function Connect({ first = 'code', code: given, onBack }: { first?: 'code' | 'setup'; code?: string; onBack?: () => void }) {
  const phone = useStore((state) => state.phone)
  const [way, setWay] = useState(first)
  const [code, setCode] = useState(given ?? '')
  const [now, setNow] = useState<{ names: string[]; at: number; part?: number; trust?: { fingerprint: string; kind: string }; bad?: string } | null>(null)
  const [form, setForm] = useState(() => JSON.parse(sessionStorage.getItem('setup') ?? 'null') ?? { host: '', port: '22', user: 'ubuntu', name: '' })
  const [by, setBy] = useState<'key' | 'password'>('key')
  const [key, setKey] = useState('')
  const [pass, setPass] = useState('')
  const [password, setPassword] = useState('')
  const file = useRef<HTMLInputElement>(null)
  useEffect(() => hear<SetupStep>('setup', (step) => {
    if (step.step === 'names') setNow({ names: step.all, at: 0 })
    else if (step.step === 'at') setNow((old) => old && { ...old, at: step.at, part: undefined, trust: undefined })
    else if (step.step === 'part') setNow((old) => old && { ...old, part: step.done })
    else if (step.step === 'trust') setNow((old) => old && { ...old, trust: step })
    else if (step.step === 'failed') { native.buzz('no'); setNow((old) => ({ names: old?.names ?? ['Connecting'], at: old?.at ?? 0, bad: step.why })) }
    else { native.buzz('yes'); say(`${step.name} is connected`); setNow(null); home() }
  }), [])
  useEffect(() => { if (given) setCode(given) }, [given])
  const pair = () => { setNow({ names: ['Finding your server', 'Checking that it is the right one', 'Pairing this phone'], at: 0 }); native.pair(clean(code), phone.model) }
  const setup = () => { sessionStorage.setItem('setup', JSON.stringify(form)); setNow({ names: ['Connecting'], at: 0 }); native.setup({ ...form, port: Number(form.port) || 22, host: form.host.trim(), user: form.user.trim(), ...(by === 'key' ? { key, pass } : { password }), device: phone.model }) }
  const leave = () => { if (now) { native.cancel(); setNow(null) } else if (onBack) onBack(); else back() }
  // Going back ends what is going on first.
  const last = useRef(leave)
  last.current = leave
  useEffect(() => (now || onBack ? cover(() => last.current()) : undefined), [!!now, !!onBack])
  const read = async (chosen?: File) => { if (!chosen) return; const text = chosen.size < 30_000 ? await chosen.text() : ''; if (/PRIVATE KEY|PuTTY-User-Key/.test(text)) setKey(text); else say(/^(ssh-|ecdsa-)/.test(text) ? 'That is the public half. Choose the private key, the file without .pub' : 'That is not a private key', true) }
  const good = clean(code).startsWith('HX1') && clean(code).length > 90
  const ready = form.host.trim() && form.user.trim() && (by === 'key' ? key : password)
  if (now) return <Page title={now.bad ? 'That did not work' : 'Connecting'} foot={now.bad ? <div className="keys keys-two"><Key wide onClick={leave}>Change it</Key><Key wide kind="main" onClick={() => (way === 'code' ? pair() : setup())}>Try again</Key></div> : now.trust ? <div className="keys keys-two"><Key wide onClick={() => { native.answer(false); setNow(null) }}>No</Key><Key wide kind="main" onClick={() => { native.answer(true); setNow({ ...now, trust: undefined }) }}>Yes, go on</Key></div> : <Key wide onClick={leave}>Cancel</Key>}>
    <ol className="steps">{now.names.map((name, i) => <li key={name} data-state={now.bad && i === now.at ? 'bad' : i < now.at ? 'done' : i === now.at ? 'now' : 'open'}><i>{i < now.at ? <Icon name="check" size={16} /> : i === now.at ? now.bad ? <Icon name="alert" size={16} /> : <i className="turn" /> : <i />}</i><span>{name}{i === now.at && !now.bad && now.part !== undefined && `, ${now.part}%`}</span></li>)}</ol>
    {now.bad && <p className="feed-note" data-bad="true" role="alert">{now.bad}</p>}
    {now.trust && <div className="stack in-new" style={{ marginTop: 18 }}><b style={{ padding: '0 4px', fontSize: 18 }}>Is this your server?</b><p className="soft" style={{ padding: '0 4px' }}>It shows this fingerprint. If your provider or another app shows the same one, it is yours. The phone remembers it and notices when somebody else answers in its place.</p><code className="print">{now.trust.fingerprint}</code></div>}
  </Page>
  return <Page title="Connect a server" foot={way === 'code' ? <Key wide kind="main" disabled={!good} onClick={pair}>Pair this phone</Key> : <Key wide kind="main" disabled={!ready} onClick={setup}>Set it up</Key>}>
    <div style={{ marginBottom: 20 }}><Segments label="How to connect" value={way} onChange={setWay} all={[{ id: 'setup', name: 'Set up for me' }, { id: 'code', name: 'I have a code' }]} /></div>
    {way === 'code' ? <div className="stack"><Area name="Code from your server" code rows={5} value={code} onChange={setCode} placeholder="HX1…" about={code && !good ? 'It begins with HX1 and has more than 90 letters and digits. Copy all of it.' : 'It works once, and only for ten minutes.'} /><Key wide icon="copy" onClick={() => void native.paste().then((text) => (text ? setCode(text) : say('There is nothing to paste')))}>Paste</Key>
      <Group title="Where to get it" about="Run this on your server, where Harnex is installed already. Everything it shows below the picture is the code."><div className="row"><code className="code row-in">harnex pair</code><Copy text="harnex pair" /></div></Group></div>
      : <div className="stack"><p className="soft" style={{ padding: '0 4px' }}>The app logs in once over SSH, installs Harnex and pairs this phone. {by === 'key' ? 'Your key' : 'Your password'} is used for that alone and is not kept.</p>
        <Field name="Address of the server" code inputMode="url" value={form.host} onChange={(host) => setForm({ ...form, host })} placeholder="140.238.0.1" about="On Oracle: Compute, Instances, Public IP address." />
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 104px', gap: 10 }}><Field name="User" code value={form.user} onChange={(user) => setForm({ ...form, user })} about="Ubuntu: ubuntu. Oracle Linux: opc." /><Field name="SSH port" code inputMode="numeric" value={form.port} onChange={(port) => setForm({ ...form, port })} /></div>
        <Segments label="How you log in" value={by} onChange={setBy} all={[{ id: 'key', name: 'Key file' }, { id: 'password', name: 'Password' }]} />
        {by === 'key' ? <><div className="rows"><Row icon="key" title={key ? 'The key is ready' : 'Choose your private key'} about={key ? 'Press to choose another one' : 'The .key file you got when you made the server'} end={key ? <span className="row-check" style={{ color: 'var(--good)' }}><Icon name="check" size={18} /></span> : undefined} onClick={() => file.current?.click()} /><Row icon="copy" title="Paste it instead" end={<i />} onClick={() => void native.paste().then((text) => (/PRIVATE KEY/.test(text) ? setKey(text) : say('There is no private key to paste', true)))} /></div><input ref={file} type="file" hidden onChange={(event) => { void read(event.target.files?.[0]); event.target.value = '' }} />{/ENCRYPTED/.test(key) && <Secret name="Passphrase of the key" value={pass} onChange={setPass} />}</> : <Secret name="Password" value={password} onChange={setPassword} />}
        <Field name="Name" value={form.name} onChange={(name) => setForm({ ...form, name })} placeholder="My server" /></div>}
  </Page>
}
