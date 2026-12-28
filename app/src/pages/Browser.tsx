/** The browser of the server. The page lives there, and stays there: the phone only sees it and moves it. */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { go, show, usePlace } from '../nav'
import { Bare, Deeds, Group, Key, None, Row, Sheet, sure } from '../parts/Ui'
import { Behind, room } from '../parts/Work'
import { act, ask, isOld, look, say, tellServer, useChat, useServer } from '../store'
import type { Port, View } from '../types'
import { whoOf } from '../who'
import { some } from '../words'

let current = ''
/** Shows a tab, like the one an agent uses. */
export function watchView(id: string) { current = id; show('browser'); dispatchEvent(new CustomEvent('view', { detail: id })) }

const isAddress = (text: string) => /^https?:\/\//i.test(text) || (!/\s/.test(text) && (/^(localhost|127\.0\.0\.1)(:\d+)?(\/|$)/.test(text) || /^[^\s/]+\.[a-z]{2,}(:\d+)?(\/|$|\?)/i.test(text) || /^\d+\.\d+\.\d+\.\d+/.test(text)))
const toAddress = (text: string) => (/^\d{2,5}$/.test(text) ? `http://localhost:${text}` : isAddress(text) ? text : `https://duckduckgo.com/?q=${encodeURIComponent(text)}`)
const nice = (url: string) => { if (!url || url === 'about:blank') return ''; try { const at = new URL(url); return `${at.host.replace(/^www\./, '')}${at.pathname === '/' ? '' : at.pathname}` } catch { return url } }

export default function Browser() {
  const server = useServer()!
  const place = usePlace()
  const [now, setNow] = useState(current)
  const [text, setText] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [tabs, setTabs] = useState(false)
  const [more, setMore] = useState(false)
  const [wide, setWide] = useState(localStorage.getItem('view-wide') === 'yes')
  const [keys, setKeys] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => { const on = (event: Event) => setNow((event as CustomEvent).detail); addEventListener('view', on); return () => removeEventListener('view', on) }, [])
  useEffect(() => { current = now }, [now])
  const view = server.views.find((each) => each.id === now)
  const seen = place.tab === 'browser' && !place.stack.length
  if (isOld(server)) return <><header className="top"><h1>Browser</h1></header><div className="scroll"><Behind /><None icon="globe" title="A browser on your server">It comes with the new version of the server.</None></div></>
  if (!server.browser) return <><header className="top"><h1>Browser</h1></header><div className="scroll"><None icon="globe" title="A browser on your server" keys={<Key kind="main" icon="download" busy={busy} onClick={() => { setBusy(true); void act<{ id: string }>('browser.get', room()).then((term) => { setBusy(false); if (term) go({ page: 'terminal', id: term.id }) }) }}>Get the browser</Key>}>Chromium is put on your server, about 600 MB. You move it from here, and agents can look at pages in it like people do.</None></div></>

  const open = async (address: string) => {
    setText(null); input.current?.blur(); setBusy(true)
    if (view?.taken) await act('view.steer', { id: view.id, how: 'go', url: toAddress(address) })
    else { const id = await act<string>('view.open', { url: toAddress(address) }, 90_000); if (id) setNow(id) }
    setBusy(false)
  }
  const steer = (how: string) => { native.buzz('tick'); if (view) void act('view.steer', { id: view.id, how }) }
  const close = async (id: string) => { await act('view.steer', { id, how: 'stop' }); if (id === now) setNow(server.views.find((each) => each.id !== id && !each.chat)?.id ?? '') }
  const mine = server.views.filter((each) => !each.chat), theirs = server.views.filter((each) => each.chat)
  return <div className="web">
    <form className="web-bar" onSubmit={(event) => { event.preventDefault(); if (text?.trim()) void open(text.trim()) }}>
      <label className="web-at" data-busy={busy || view?.loading}><Icon name={view?.url.startsWith('https:') ? 'lock' : view?.url ? 'globe' : 'search'} size={16} /><span className="sr">Address</span>
        <input ref={input} value={text ?? nice(view?.url ?? '')} placeholder="Address or search" inputMode="url" enterKeyHint="go" autoCapitalize="none" autoCorrect="off" spellCheck={false} onFocus={(event) => { setText(view?.url ?? ''); const field = event.currentTarget; requestAnimationFrame(() => field.select()) }} onBlur={() => setTimeout(() => setText(null), 120)} onChange={(event) => setText(event.target.value)} />
        {text !== null ? text && <button type="button" className="bare" aria-label="Clear" onPointerDown={(event) => event.preventDefault()} onClick={() => setText('')}><Icon name="close" size={14} /></button> : view && <Bare icon="reload" label="Load it again" size={17} onClick={() => steer('reload')} />}
      </label>
      {server.views.length > 0 && <button type="button" className="web-tabs" aria-label={some(server.views.length, 'tab')} onClick={() => setTabs(true)}><b>{server.views.length}</b></button>}
    </form>
    {(busy || view?.loading) && <i className="web-line" />}
    {view ? seen && <Stage key={view.id} view={view} wide={wide} keys={keys} onKeys={setKeys} /> : <Start onOpen={(address) => void open(address)} />}
    {view && <div className="web-keys">
      {view.taken ? <><Bare icon="back" label="Back" onClick={() => steer('back')} /><Bare icon="right" label="Forward" onClick={() => steer('forward')} /><Bare icon="keyboard" label="Keyboard" pressed={keys} onClick={() => setKeys(!keys)} />{!view.chat && <Bare icon={wide ? 'desktop' : 'phone'} label={wide ? 'Show it like on a phone' : 'Show it like on a computer'} onClick={() => { localStorage.setItem('view-wide', wide ? 'no' : 'yes'); setWide(!wide) }} />}<Bare icon="more" label="More" onClick={() => setMore(true)} /></>
        : <Watched view={view} onTake={() => steer('take')} />}
      {view.taken && view.chat && <Key onClick={() => steer('give')}>Give it back</Key>}
    </div>}
    <Sheet open={tabs} onClose={() => setTabs(false)} title="Tabs"><div className="stack">
      <Key wide kind="main" icon="plus" onClick={() => { setTabs(false); setNow('') }}>New tab</Key>
      {mine.length > 0 && <Group title="Yours">{mine.map((each) => <div key={each.id} className="row"><span className="row-icon"><Icon name={each.id === now ? 'eye' : 'globe'} size={20} /></span><button type="button" className="row-in" aria-current={each.id === now || undefined} onClick={() => { setNow(each.id); setTabs(false) }}><b className="one-line">{each.title || nice(each.url) || 'New tab'}</b><small className="one-line">{nice(each.url)}</small></button><Bare icon="close" size={16} label={`Close ${each.title || 'this tab'}`} onClick={() => void close(each.id)} /></div>)}</Group>}
      {theirs.length > 0 && <Group title="Used by agents" about="Look at what they do. You can take over at any time.">{theirs.map((each) => <Theirs key={each.id} view={each} onOpen={() => { setNow(each.id); setTabs(false) }} />)}</Group>}
    </div></Sheet>
    <Deeds open={more} onClose={() => setMore(false)} title={view?.title || 'This page'} all={view ? [
      { icon: 'copy', name: 'Copy its address', run: () => { native.copy(view.url); say('Copied') } },
      { icon: 'out', name: 'Open it on the phone', about: 'In your own browser, without what you are signed in to here', run: () => native.browse(view.url) },
      { icon: 'chat', name: 'Ask an agent about it', run: () => { dispatchEvent(new CustomEvent('words', { detail: { to: 'new', text: `Look at ${view.url} and ` } })); show('home') } },
      { icon: 'close', name: 'Close this tab', danger: true, run: () => void close(view.id) },
    ] : []} />
  </div>
}

function Theirs({ view, onOpen }: { view: View; onOpen: () => void }) {
  const chat = useChat(view.chat), server = useServer(), who = whoOf(server, chat?.agent ?? '')
  return <button type="button" className="row" onClick={onOpen}><span className="row-icon"><Mark icon={who.icon} name={who.name} size={20} /></span><span className="row-in"><b className="one-line">{chat?.title ?? 'An agent'}</b><small className="one-line">{nice(view.url)}</small></span><span className="row-go"><Icon name="right" size={14} /></span></button>
}
function Watched({ view, onTake }: { view: View; onTake: () => void }) {
  const chat = useChat(view.chat), server = useServer(), who = whoOf(server, chat?.agent ?? '')
  return <><span className="web-who"><Mark icon={who.icon} name={who.name} size={20} /><span><b>{who.name} uses it</b><small className="one-line">{chat?.title}</small></span></span><Key kind="main" icon="hand" onClick={onTake}>Take over</Key></>
}

/** Before any address: what runs on this very server is the nearest thing to look at. */
function Start({ onOpen }: { onOpen: (address: string) => void }) {
  const [ports, setPorts] = useState<Port[]>([])
  const apps = useServer()!.apps
  useEffect(() => { void ask<Port[]>('server.ports').then((all) => setPorts(all.filter((port) => port.port > 1000 && port.port < 20_000 && port.port !== 5353 && !/^(sshd?|harnex|systemd.*|cupsd|chrom.*)$/.test(port.name)).sort((a, b) => Number(own(b)) - Number(own(a)) || a.port - b.port)), () => {}) }, [])
  const own = (port: Port) => apps.some((app) => app.pid === port.pid)
  const forget = async () => {
    if (!await sure({ title: 'Forget everything?', text: 'You are signed out of every site in this browser, and its tabs close. Agents that use it start with an empty one.', yes: 'Forget', danger: true })) return
    if (await act('browser.forget', {}, 30_000) === undefined) return
    localStorage.removeItem('view-last'); setTold((now) => now + 1); say('The browser is empty now')
  }
  const [, setTold] = useState(0)
  const last = JSON.parse(localStorage.getItem('view-last') ?? '[]') as string[]
  return <div className="scroll"><div className="hello" style={{ minHeight: 190 }}><Icon name="globe" size={46} /><h1>Browse from your server</h1><p>Pages load there, not on your phone. What you sign in to stays signed in there too, for you and for agents you let use it.</p></div>
    {ports.length > 0 && <Group title="Running on this server">{ports.slice(0, 8).map((port) => <Row key={port.port} icon="play" title={apps.find((app) => app.pid === port.pid)?.name || port.name || `Port ${port.port}`} about={`localhost:${port.port}`} onClick={() => onOpen(`http://localhost:${port.port}`)} />)}</Group>}
    {last.length > 0 && <Group title="Lately">{last.map((url) => <Row key={url} icon="reset" title={<span className="one-line">{nice(url)}</span>} onClick={() => onOpen(url)} />)}</Group>}
    <Group about="Signs you out of every site in this browser and closes its tabs."><Row icon="trash" title="Forget everything" onClick={() => void forget()} /></Group>
  </div>
}

interface Frame { jpeg?: string; width: number; height: number; why?: string; over?: boolean }
type Focus = null | { writes: string } | { choices: string[]; at: number }
function Stage({ view, wide, keys, onKeys }: { view: View; wide: boolean; keys: boolean; onKeys: (on: boolean) => void }) {
  const box = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null), field = useRef<HTMLTextAreaElement>(null), dot = useRef<HTMLElement>(null)
  const [why, setWhy] = useState('')
  const [first, setFirst] = useState(false)
  const [list, setList] = useState<{ choices: string[]; at: number } | null>(null)
  const page = useRef({ width: 1280, height: 800 })
  /** How it is moved and made larger with two fingers. */
  const lens = useRef({ x: 0, y: 0, scale: 1 })
  const { id } = view
  const mine = !view.chat
  const live = useRef(view); live.current = view
  const typing = useRef(keys); typing.current = keys || (document.activeElement === field.current && !!field.current)
  /** Where the page was pressed last, from its top. */
  const pressed = useRef(0)

  const place = useCallback(() => {
    const element = canvas.current, room = box.current
    if (!element || !room) return
    const { width: wide, height: high } = page.current
    // The person's own tabs are as wide as the phone. While the keyboard is up they stay as they are and move up instead.
    const fits = mine ? room.clientWidth / wide : Math.min(room.clientWidth / wide, room.clientHeight / high)
    const width = wide * fits, height = high * fits, now = lens.current
    const keep = (at: number, size: number, space: number, middle: boolean) => (size > space + 1 ? Math.min(0, Math.max(at, space - size)) : middle ? (space - size) / 2 : 0)
    now.x = keep(now.x, width * now.scale, room.clientWidth, true); now.y = keep(now.y, height * now.scale, room.clientHeight, !mine)
    element.style.width = `${width}px`; element.style.height = `${height}px`
    element.style.transform = `translate(${now.x}px, ${now.y}px) scale(${now.scale})`
  }, [mine])
  const spot = (clientX: number, clientY: number) => { const at = canvas.current!.getBoundingClientRect(); return { x: ((clientX - at.left) / at.width) * page.current.width, y: ((clientY - at.top) / at.height) * page.current.height, in: clientX >= at.left && clientX <= at.right && clientY >= at.top && clientY <= at.bottom, by: page.current.width / at.width } }

  // What is shown. A picture is only asked for once the one before is on the screen.
  useEffect(() => {
    let gone = false, drawing = false
    let next: Frame | null = null
    const draw = async (frame: Frame) => {
      drawing = true
      try {
        const bytes = Uint8Array.from(atob(frame.jpeg!), (letter) => letter.charCodeAt(0))
        const picture = await createImageBitmap(new Blob([bytes], { type: 'image/jpeg' }))
        const element = canvas.current
        if (!gone && element) {
          if (element.width !== picture.width || element.height !== picture.height) { element.width = picture.width; element.height = picture.height }
          element.getContext('2d', { alpha: false })!.drawImage(picture, 0, 0)
          if (page.current.width !== frame.width || page.current.height !== frame.height) { page.current = { width: frame.width, height: frame.height }; lens.current = { x: 0, y: 0, scale: 1 } }
          place()
          setFirst(true)
        }
        picture.close()
      } catch { /* A broken picture is followed by a good one. */ }
      drawing = false
      if (gone) return
      tellServer('view.seen', { id })
      if (next) { const one = next; next = null; void draw(one) }
    }
    const stop = look<null, Frame>(`view:${id}`, undefined, (frame) => {
      if (frame.why) return setWhy(frame.why)
      if (frame.over) return setWhy('This page was closed.')
      setWhy('')
      if (!frame.jpeg) return
      if (drawing) { if (next) tellServer('view.seen', { id }); next = frame } else void draw(frame)
    })
    return () => { gone = true; stop() }
  }, [id, place])

  // The page is as large as the room it has here, so that nothing has to be made smaller.
  useLayoutEffect(() => {
    let timer = 0, sent = ''
    const measure = () => {
      place()
      if (!mine) return
      const { clientWidth: width, clientHeight: height } = box.current!
      // The keyboard covers a part of it for a while. That is no reason to lay the page out anew, only to show what is written in.
      if (typing.current) { const now = lens.current; now.y = Math.min(0, height * 0.4 - (pressed.current / page.current.height) * canvas.current!.offsetHeight * now.scale); place(); return }
      const size = wide ? { width: 1280, height: Math.round((1280 * height) / width), scale: 1.5, mobile: false } : { width, height, scale: Math.min(devicePixelRatio, 2), mobile: true }
      clearTimeout(timer)
      timer = window.setTimeout(() => { const now = JSON.stringify(size); if (now !== sent) { sent = now; void act('view.fit', { id, size }, 30_000) } }, sent ? 250 : 0)
    }
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(box.current!)
    return () => { clearTimeout(timer); watch.disconnect() }
  }, [id, wide, mine, place])
  useEffect(() => { if (view.url.startsWith('http') && mine) { const last = (JSON.parse(localStorage.getItem('view-last') ?? '[]') as string[]).filter((url) => url !== view.url && nice(url) !== nice(view.url)); localStorage.setItem('view-last', JSON.stringify([view.url, ...last].slice(0, 6))) } }, [view.url, mine])

  const send = (input: object) => tellServer('view.input', { id, input })

  // Fingers ------------------------------------------------------------------------------------
  useEffect(() => {
    const room = box.current!
    let from: { x: number; y: number; at: number } | null = null, last = { x: 0, y: 0, at: 0 }, moved = false, two = 0, middle = { x: 0, y: 0 }
    let wheel = { dx: 0, dy: 0 }, speed = { x: 0, y: 0 }, frame = 0, roll = 0
    const free = () => live.current.taken
    const flush = () => { frame = 0; if (Math.abs(wheel.dx) + Math.abs(wheel.dy) < 0.5 || !from) return; const at = spot(from.x, from.y); send({ do: 'wheel', x: at.x, y: at.y, dx: wheel.dx * at.by, dy: wheel.dy * at.by }); wheel = { dx: 0, dy: 0 } }
    const push = (dx: number, dy: number) => { wheel.dx += dx; wheel.dy += dy; if (!frame) frame = requestAnimationFrame(() => setTimeout(flush, 16)) }
    const start = (event: TouchEvent) => {
      cancelAnimationFrame(roll)
      if (event.touches.length === 2) { const [a, b] = event.touches; two = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY); middle = { x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2 }; from = null; return }
      if (event.touches.length > 1) return
      const touch = event.touches[0]
      from = { x: touch.clientX, y: touch.clientY, at: event.timeStamp }; last = { ...from }; moved = false; speed = { x: 0, y: 0 }
    }
    const move = (event: TouchEvent) => {
      event.preventDefault()
      if (event.touches.length === 2 && two) {
        const [a, b] = event.touches, apart = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY), now = { x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2 }
        const old = lens.current, scale = Math.min(5, Math.max(1, (old.scale * apart) / two)), rect = canvas.current!.getBoundingClientRect(), by = scale / old.scale, at = room.getBoundingClientRect()
        lens.current = { scale, x: now.x - at.left - (middle.x - rect.left) * by, y: now.y - at.top - (middle.y - rect.top) * by }
        two = apart; middle = now
        return place()
      }
      if (!from) return
      const touch = event.touches[0], dx = last.x - touch.clientX, dy = last.y - touch.clientY
      if (!moved && Math.hypot(touch.clientX - from.x, touch.clientY - from.y) < 8) return
      moved = true
      const time = Math.max(1, event.timeStamp - last.at)
      speed = { x: speed.x * 0.6 + (dx / time) * 0.4, y: speed.y * 0.6 + (dy / time) * 0.4 }
      last = { x: touch.clientX, y: touch.clientY, at: event.timeStamp }
      // Made larger, a finger moves the picture first, and the page only from its edge on.
      if (lens.current.scale > 1.01 || !free() || typing.current) { const before = { ...lens.current }; lens.current.x -= dx; lens.current.y -= dy; place(); const rest = { x: dx + (lens.current.x - before.x), y: dy + (lens.current.y - before.y) }; if (free() && (Math.abs(rest.x) > 0.5 || Math.abs(rest.y) > 0.5)) push(rest.x, rest.y); return }
      push(dx, dy)
    }
    const end = (event: TouchEvent) => {
      if (event.touches.length) { two = 0; return }
      two = 0
      if (!from) return
      if (!moved) {
        if (event.timeStamp - from.at > 600) return
        if (!free()) return
        const at = spot(from.x, from.y)
        if (!at.in) return
        event.preventDefault()
        pressed.current = at.y
        ping(from.x, from.y)
        void act<Focus>('view.input', { id, input: { do: 'tap', x: at.x, y: at.y } }).then((focus) => { if (!focus) return onKeys(false); if ('choices' in focus) setList(focus); else { if (field.current) field.current.inputMode = ({ number: 'decimal', tel: 'tel', email: 'email', url: 'url', search: 'search' } as Record<string, string>)[focus.writes] ?? 'text'; onKeys(true) } })
        return
      }
      if (lens.current.scale > 1.01 || !free() || event.timeStamp - last.at > 60) return
      // It rolls on for a while, like everything else on a phone.
      let before = performance.now()
      const step = (now: number) => { const time = Math.min(40, now - before); before = now; speed.x *= 0.995 ** time; speed.y *= 0.995 ** time; if (Math.hypot(speed.x, speed.y) < 0.03) { from = null; return } push(speed.x * time, speed.y * time); roll = requestAnimationFrame(step) }
      if (Math.hypot(speed.x, speed.y) > 0.15) roll = requestAnimationFrame(step)
    }
    const ping = (x: number, y: number) => { native.buzz('tick'); const element = dot.current!, at = room.getBoundingClientRect(); element.style.left = `${x - at.left}px`; element.style.top = `${y - at.top}px`; element.getAnimations().forEach((each) => each.cancel()); element.animate([{ opacity: 0.7, transform: 'translate(-50%, -50%) scale(.3)' }, { opacity: 0, transform: 'translate(-50%, -50%) scale(1.25)' }], { duration: 380, easing: 'ease-out' }) }
    // With a mouse, for a phone that has one, and for trying it out in a browser.
    const roller = (event: WheelEvent) => { event.preventDefault(); if (!free()) return; from = { x: event.clientX, y: event.clientY, at: 0 }; push(event.deltaX, event.deltaY) }
    room.addEventListener('touchstart', start, { passive: true }); room.addEventListener('touchmove', move, { passive: false }); room.addEventListener('touchend', end); room.addEventListener('touchcancel', () => { from = null; two = 0 }); room.addEventListener('wheel', roller, { passive: false })
    return () => { cancelAnimationFrame(roll); cancelAnimationFrame(frame); room.removeEventListener('touchstart', start); room.removeEventListener('touchmove', move); room.removeEventListener('touchend', end); room.removeEventListener('wheel', roller) }
  }, [id, place])

  // Letters --------------------------------------------------------------------------------------
  // The keyboard of the phone changes words it wrote before, so what is different is what is sent.
  const typed = useRef('')
  const clear = () => { typed.current = ''; if (field.current) field.current.value = '' }
  useEffect(() => { if (keys) { clear(); field.current?.focus() } else field.current?.blur() }, [keys])
  const write = (value: string) => {
    const old = typed.current
    let same = 0
    while (same < old.length && same < value.length && old[same] === value[same]) same++
    for (let i = [...old.slice(same)].length; i > 0; i--) send({ do: 'key', key: 'Backspace' })
    const fresh = value.slice(same)
    if (fresh.includes('\n')) { const [before, after] = [fresh.slice(0, fresh.indexOf('\n')), fresh.slice(fresh.indexOf('\n') + 1)]; if (before) send({ do: 'text', text: before }); send({ do: 'key', key: 'Enter' }); if (after) send({ do: 'text', text: after }); return clear() }
    if (fresh) send({ do: 'text', text: fresh })
    typed.current = value
  }
  return <div className="stage" ref={box}>
    <canvas ref={canvas} aria-label={`The page ${view.title || nice(view.url)}`} role="img" />
    <i ref={dot} className="stage-dot" />
    {why ? <div className="stage-why"><None icon="globe" title="Nothing to show">{why}</None></div> : !first && <div className="stage-why"><i className="turn" /></div>}
    <textarea ref={field} className="stage-keys" aria-label="Type into the page" autoCapitalize="none" autoComplete="off" autoCorrect="off" spellCheck={false} onBlur={() => onKeys(false)} onInput={(event) => write(event.currentTarget.value)} onKeyDown={(event) => { if (event.key === 'Backspace' && !event.currentTarget.value) send({ do: 'key', key: 'Backspace' }); else if (event.key === 'Tab') { event.preventDefault(); send({ do: 'key', key: 'Tab' }); clear() } else if (/^(Arrow|Escape)/.test(event.key)) { send({ do: 'key', key: event.key }); clear() } }} />
    {keys && <div className="stage-more" onPointerDown={(event) => event.preventDefault()}>{[['Tab', 'Tab'], ['Esc', 'Escape'], ['←', 'ArrowLeft'], ['↑', 'ArrowUp'], ['↓', 'ArrowDown'], ['→', 'ArrowRight'], ['Delete', 'Backspace'], ['Enter', 'Enter']].map(([name, key]) => <button key={key} type="button" aria-label={key} onMouseDown={(event) => event.preventDefault()} onClick={() => { send({ do: 'key', key }); clear() }}>{name}</button>)}<button type="button" onMouseDown={(event) => event.preventDefault()} onClick={() => void native.paste().then((text) => (text ? send({ do: 'text', text }) : say('There is nothing to paste')))}>Paste</button></div>}
    <Sheet open={!!list} onClose={() => setList(null)} title="Choose"><div className="rows">{list?.choices.map((choice, i) => <Row key={i} title={choice} chosen={i === list.at} onClick={() => { send({ do: 'choose', at: i }); setList(null) }} />)}</div></Sheet>
  </div>
}
