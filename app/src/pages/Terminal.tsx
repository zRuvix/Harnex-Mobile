import { FitAddon } from '@xterm/addon-fit'
import { Terminal as Xterm } from '@xterm/xterm'
import '@xterm/xterm/css/xterm.css'
import { useEffect, useRef, useState } from 'react'
import { hear, native } from '../native'
import { back, instead } from '../nav'
import { Bare, Deeds, Field, Key, None, Page, Sheet, sure, Waits } from '../parts/Ui'
import { room } from '../parts/Work'
import { act, look, say, tellServer, useServer } from '../store'
import { Mark } from '../icons'
import type { Term } from '../types'

const letters = (text: string) => { const bytes = new TextEncoder().encode(text); let all = ''; for (const byte of bytes) all += String.fromCharCode(byte); return btoa(all) }
const bytes = (data: string) => Uint8Array.from(atob(data), (letter) => letter.charCodeAt(0))
const size = () => Number(localStorage.getItem('term-size') ?? 13)

let last = ''
export default function TerminalPage({ id, folder }: { id?: string; folder?: string }) {
  const server = useServer()!, { terms } = server
  const [now, setNow] = useState(id ?? (folder ? '' : last))
  const [more, setMore] = useState(false)
  const [text, setText] = useState('')
  const making = useRef(false)
  const term = terms.find((each) => each.id === now)
  const make = async (at = '') => { if (making.current) return; making.current = true; const made = await act<Term>('term.new', { folder: at, ...room() }); making.current = false; if (made) setNow(made.id) }
  useEffect(() => { if (folder) void make(folder); else if (!term) { if (terms.length) setNow(terms.at(-1)!.id); else void make() } }, [])
  useEffect(() => { last = now }, [now])
  const close = async (gone: Term) => { const left = terms.filter((each) => each.id !== gone.id); await act('term.close', { id: gone.id }); if (left.length) setNow(left.at(-1)!.id); else back() }
  const agent = server.agents.find((each) => each.id === term?.agent)
  const job = term && WHAT[term.what]
  return <Page title={term ? agent && term.what === 'open' ? agent.name : term.name : 'Terminal'} about={term?.ended ? job ? term.code ? 'It did not work' : job.done : 'It has ended' : job?.now ?? 'It stays open while you are away'} flat keys={<>{!job && <Bare icon="plus" label="New terminal" onClick={() => void make(term?.folder ?? '')} />}<Bare icon="more" label="More for this terminal" disabled={!term} onClick={() => setMore(true)} /></>}>
    {terms.length > 1 && !job && <div className="term-tabs" role="tablist" aria-label="Terminals">{terms.map((each) => <button key={each.id} type="button" role="tab" aria-selected={each.id === now} onClick={() => setNow(each.id)}>{each.name}</button>)}</div>}
    {term ? <><Screen key={term.id} id={term.id} ended={term.ended} quiet={term.what === 'install' || term.what === 'remove' || term.what === 'browser'} onText={job || term.what === 'open' ? setText : undefined} />{(job || term.what === 'open') && <Helps key={`${term.id}h`} term={term} text={text} onOver={() => { back(); if (term.ended) void act('term.close', { id: term.id }) }} />}</> : making.current || !terms.length ? <Waits label="Opening a terminal" /> : <None icon="terminal" title="This terminal is closed" />}
    {term && <Deeds open={more} onClose={() => setMore(false)} title={term.name} all={[
      { icon: 'pen', name: 'Rename', run: () => void sure({ title: 'Rename this terminal', field: { name: 'Name', value: term.name }, yes: 'Rename' }).then((yes) => yes && void act('term.name', { id: term.id, name: yes.text })) },
      { icon: 'plus', name: 'Larger letters', run: () => dispatchEvent(new CustomEvent('term', { detail: 1 })) }, { icon: 'minus', name: 'Smaller letters', run: () => dispatchEvent(new CustomEvent('term', { detail: -1 })) },
      { icon: 'copy', name: 'Copy all of it', run: () => dispatchEvent(new CustomEvent('term', { detail: 'copy' })) },
      { icon: 'close', name: 'Close', about: term.ended ? undefined : 'What runs in it ends', danger: true, run: () => void (term.ended ? close(term) : sure({ title: 'Close this terminal?', text: 'What still runs in it ends.', yes: 'Close', danger: true }).then((yes) => yes && void close(term))) },
    ]} />}
  </Page>
}

const WHAT: Record<string, { now: string; done: string }> = {
  install: { now: 'It is being installed', done: 'It is installed' }, remove: { now: 'It is being removed', done: 'It is removed' },
  login: { now: 'Sign in here', done: 'Signed in' }, logout: { now: 'Signing out', done: 'Signed out' }, browser: { now: 'The browser is being installed', done: 'The browser is there' },
}
/** Addresses and codes in what a program wrote, also when a narrow screen broke them in two. */
export function findHelp(text: string) {
  const urls = [...text.matchAll(/https?:\/\/[^\s"'<>│┃|]+/g)].map((found) => found[0].replace(/[).,;:]+$/, '')).filter((url) => !/^https?:\/\/(localhost|127\.0\.0\.1)/.test(url))
  const page = urls.filter((url) => /auth|login|device|sign|oauth|activate|verif|connect|token|sso/i.test(url)).at(-1)
  const code = [...text.matchAll(/(?:code|Code|CODE)[^\n]{0,60}?[\s:]([A-Z0-9]{4}-[A-Z0-9]{4,5}|[A-Z0-9]{8}|[A-Z0-9]{6})(?![\w-])/g)].map((found) => found[1]).filter((code) => /\d/.test(code) || code.includes('-')).at(-1) ?? [...text.matchAll(/^\s*([A-Z0-9]{4}-[A-Z0-9]{4,5})\s*$/gm)].at(-1)?.[1]
  // The page sends the person back to an address of the server, which the phone cannot open.
  let returns = false
  if (page) try { returns = /^http:\/\/(localhost|127\.0\.0\.1)/.test(decodeURIComponent(new URL(page).searchParams.get('redirect_uri') ?? new URL(page).searchParams.get('callback') ?? new URL(page).searchParams.get('callback_url') ?? '')) || /(redirect|callback)[^&]*=http(%3A|:)(%2F|\/){2}(localhost|127\.0\.0\.1)/i.test(page) } catch { /* Not one that can be read. */ }
  return { page, code, returns }
}
/** What the person would otherwise have to pick out of a terminal with a finger. */
function Helps({ term, text, onOver }: { term: Term; text: string; onOver: () => void }) {
  const agent = useServer()!.agents.find((each) => each.id === term.agent)
  const [open, setOpen] = useState(false)
  const [went, setWent] = useState(false)
  const [address, setAddress] = useState('')
  const [busy, setBusy] = useState(false)
  const signs = term.what === 'login' || term.what === 'open'
  const { page, code, returns } = signs ? findHelp(text) : { page: undefined, code: undefined, returns: false }
  const local = /^http:\/\/(localhost|127\.0\.0\.1):\d+\//.test(address.trim())
  const finish = async () => { setBusy(true); const done = await act('agent.callback', { url: address.trim() }, 30_000); setBusy(false); if (done !== undefined) { native.buzz('yes'); setOpen(false); setAddress(''); say('It has your sign-in') } }
  if (term.ended) return term.what === 'open' ? null : <footer className="page-foot"><div className="stack" style={{ gap: 8 }}>{!term.code && term.what === 'install' && agent?.state === 'sign_in' && agent.hired.way === 'account' ? <div className="keys keys-two"><Key wide onClick={onOver}>Later</Key><Key wide kind="main" icon="login" onClick={() => void act<Term>('agent.run', { id: agent.id, what: 'login', ...room() }).then((next) => { if (next) { void act('term.close', { id: term.id }); instead({ page: 'terminal', id: next.id }) } })}>Sign in now</Key></div> : <Key wide kind="main" busy={!!agent?.looking} onClick={onOver}>{term.code ? 'Back' : 'Done'}</Key>}</div></footer>
  if (!page && !code) return null
  return <><div className="helps">{agent && <Mark icon={agent.icon} name={agent.name} size={22} />}
    {code && <Key icon="copy" onClick={() => { native.copy(code); native.buzz('tick'); say('The code is copied') }}>{code}</Key>}
    {page && <Key kind={went ? undefined : 'main'} icon="out" onClick={() => { if (code) native.copy(code); setWent(true); native.browse(page) }}>Open the page</Key>}
    {returns && went && <Key kind="main" onClick={() => setOpen(true)}>The page did not open</Key>}</div>
    <Sheet open={open} onClose={() => setOpen(false)} title="Bring the sign-in back"><form className="stack" onSubmit={(event) => { event.preventDefault(); if (local) void finish() }}>
      <p className="soft">After you signed in, your browser tried to open an address that begins with http://localhost. It only exists on your server, so the page stays empty. Copy that whole address and put it here.</p>
      <Field name="Address" code value={address} onChange={setAddress} placeholder="http://localhost:1455/…" bad={address && !local ? 'It begins with http://localhost' : undefined} />
      <div className="keys keys-two"><Key wide icon="copy" onClick={() => void native.paste().then((text) => (text ? setAddress(text.trim()) : say('There is nothing to paste')))}>Paste</Key><Key wide submit kind="main" busy={busy} disabled={!local}>Finish</Key></div>
    </form></Sheet></>
}

const KEYS: [string, string, string][] = [['Esc', '\x1b', 'Escape'], ['Tab', '\t', 'Tab'], ['^C', '\x03', 'Control C'], ['↑', 'A', 'Up'], ['↓', 'B', 'Down'], ['←', 'D', 'Left'], ['→', 'C', 'Right'], ['/', '/', 'Slash'], ['-', '-', 'Minus'], ['|', '|', 'Pipe'], ['~', '~', 'Tilde'], ['Home', 'H', 'Home'], ['End', 'F', 'End'], ['PgUp', '\x1b[5~', 'Page up'], ['PgDn', '\x1b[6~', 'Page down']]
const ARROWS = new Set(['↑', '↓', '←', '→', 'Home', 'End'])

function Screen({ id, ended, quiet, onText }: { id: string; ended: boolean; /** Nothing is typed there. */ quiet?: boolean; onText?: (text: string) => void }) {
  const box = useRef<HTMLDivElement>(null)
  const screen = useRef<Xterm | null>(null)
  const until = useRef(0)
  const [hold, setHold] = useState<'' | 'ctrl' | 'alt'>('')
  const holds = useRef(hold)
  const tells = useRef(onText)
  tells.current = onText
  holds.current = hold
  const send = (text: string) => {
    let out = text
    if (holds.current === 'ctrl' && text.length === 1) { const code = text.toUpperCase().charCodeAt(0); out = code >= 64 && code < 96 ? String.fromCharCode(code - 64) : text === ' ' ? '\0' : text }
    if (holds.current === 'alt') out = `\x1b${text}`
    if (holds.current) setHold('')
    tellServer('term.write', { id, data: letters(out) })
  }
  useEffect(() => {
    const element = box.current!
    const term = new Xterm({ fontFamily: 'monospace', fontSize: size(), lineHeight: 1.15, cursorBlink: true, scrollback: 5000, allowTransparency: false, macOptionIsMeta: true, screenReaderMode: false,
      theme: { background: '#000000', foreground: '#e6e6e6', cursor: '#ffffff', cursorAccent: '#000000', selectionBackground: '#4a4a4a', black: '#3a3a3a', red: '#ff7a6d', green: '#7be08f', yellow: '#ffd84d', blue: '#7cc0ff', magenta: '#c9a2ff', cyan: '#5fe3d3', white: '#e6e6e6', brightBlack: '#8a8a8a', brightRed: '#ff9b90', brightGreen: '#a4f0b2', brightYellow: '#ffe68a', brightBlue: '#a8d6ff', brightMagenta: '#dcc3ff', brightCyan: '#95f0e5', brightWhite: '#ffffff' } })
    const fit = new FitAddon()
    term.loadAddon(fit)
    term.open(element)
    screen.current = term
    native.keyboard('raw')
    const area = element.querySelector('textarea')!
    area.setAttribute('autocapitalize', 'none'); area.setAttribute('autocomplete', 'off'); area.setAttribute('autocorrect', 'off')
    // Lines that only broke because the screen is narrow belong together.
    let reading = 0
    const read = () => { reading = 0; const buffer = term.buffer.active; let all = ''; for (let i = Math.max(0, buffer.length - 160); i < buffer.length; i++) { const line = buffer.getLine(i), next = buffer.getLine(i + 1); if (!line) continue; const text = line.translateToString(true); const full = text.length >= term.cols - 2 && /https?:\/\/\S*$/.test((all.split('\n').at(-1) ?? '') + text); all += text.replace(/^[│┃]\s?|\s?[│┃]$/g, '') + (next?.isWrapped || (full && !/^\s/.test(next?.translateToString(true) ?? ' ')) ? '' : '\n') } tells.current?.(all) }
    const wrote = term.onWriteParsed(() => { if (tells.current && !reading) reading = window.setTimeout(read, 250) })
    let sized = ''
    const measure = () => { if (!element.clientHeight) return; fit.fit(); const now = `${term.rows}x${term.cols}`; if (now !== sized) { sized = now; void act('term.size', { id, rows: term.rows, cols: term.cols }) } }
    const watch = new ResizeObserver(measure)
    watch.observe(element)
    void document.fonts.load(`${size()}px 'Geist Mono Variable'`).then(() => { term.options.fontFamily = "'Geist Mono Variable', monospace"; measure() })
    term.onData((text) => send(text))
    const typed = hear<string>('keys', send)
    const stop = look<{ data: string; until: number }, { data?: string; until: number; lost?: boolean; ended?: boolean }>(`term:${id}`, ({ data, until: at }) => { sized = ''; measure(); if (at < until.current) term.reset(); term.write(bytes(data)); until.current = at },
      (event) => { if (event.lost) { until.current = 0; term.reset(); return } if (event.data) term.write(bytes(event.data)); until.current = event.until; if (event.ended) term.write('\r\n\x1b[90mThis terminal has ended.\x1b[0m\r\n') }, () => ({ from: until.current }))
    // A finger moves through what was written.
    let from = 0, rest = 0
    const start = (event: TouchEvent) => { from = event.touches[0].clientY; rest = 0 }
    const move = (event: TouchEvent) => { if (event.touches.length > 1) return; const y = event.touches[0].clientY; rest += from - y; from = y; const line = element.clientHeight / term.rows, lines = Math.trunc(rest / line); if (lines) { rest -= lines * line; if (term.buffer.active.type === 'alternate') { const key = lines < 0 ? '\x1b[A' : '\x1b[B'; tellServer('term.write', { id, data: letters(key.repeat(Math.min(Math.abs(lines), 5))) }) } else term.scrollLines(lines) } event.preventDefault() }
    element.addEventListener('touchstart', start, { passive: true }); element.addEventListener('touchmove', move, { passive: false })
    const on = (event: Event) => { const what = (event as CustomEvent).detail; if (what === 'copy') { term.selectAll(); native.copy(term.getSelection().trim()); term.clearSelection(); say('Copied') } else { const next = Math.min(22, Math.max(9, size() + what)); localStorage.setItem('term-size', `${next}`); term.options.fontSize = next; measure() } }
    addEventListener('term', on)
    if (!quiet) term.focus()
    return () => { clearTimeout(reading); wrote.dispose(); native.keyboard('text'); typed(); stop(); watch.disconnect(); removeEventListener('term', on); element.removeEventListener('touchstart', start); element.removeEventListener('touchmove', move); term.dispose() }
  }, [id])
  const press = (name: string, code: string) => { const term = screen.current!; if (ARROWS.has(name)) tellServer('term.write', { id, data: letters(holds.current ? `\x1b[1;${holds.current === 'ctrl' ? 5 : 3}${code}` : `\x1b${term.modes.applicationCursorKeysMode ? 'O' : '['}${code}`) }); else send(code); if (holds.current) setHold(''); native.buzz('tick') }
  // The keyboard has to stay open while these are pressed.
  const stay = (event: React.PointerEvent) => event.preventDefault()
  return <>
    <div className="term" ref={box} onClick={() => !quiet && screen.current?.focus()} />
    {!ended && !quiet && <div className="term-keys" role="toolbar" aria-label="More keys" onPointerDown={stay}>
      <button type="button" aria-pressed={hold === 'ctrl'} onMouseDown={(event) => event.preventDefault()} onClick={() => setHold(hold === 'ctrl' ? '' : 'ctrl')}>Ctrl</button><button type="button" aria-pressed={hold === 'alt'} onMouseDown={(event) => event.preventDefault()} onClick={() => setHold(hold === 'alt' ? '' : 'alt')}>Alt</button>
      {KEYS.map(([name, code, label]) => <button key={name} type="button" aria-label={label} onMouseDown={(event) => event.preventDefault()} onClick={() => press(name, code)}>{name}</button>)}
      <button type="button" onMouseDown={(event) => event.preventDefault()} onClick={() => void native.paste().then((text) => (text ? tellServer('term.write', { id, data: letters(screen.current!.modes.bracketedPasteMode ? `\x1b[200~${text.replace(/\n/g, '\r')}\x1b[201~` : text.replace(/\n/g, '\r')) }) : say('There is nothing to paste')))}>Paste</button>
    </div>}
  </>
}
