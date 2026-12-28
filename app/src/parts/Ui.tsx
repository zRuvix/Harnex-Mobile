/** The few things every page is made of. */
import { AnimatePresence, animate, motion, useDragControls, useMotionValue } from 'motion/react'
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type InputHTMLAttributes, type ReactNode, type TextareaHTMLAttributes } from 'react'
import { createPortal } from 'react-dom'
import { Icon, type IconName } from '../icons'
import { native } from '../native'
import { back, cover, usePlace } from '../nav'

export const SPRING = { type: 'spring', stiffness: 520, damping: 46, mass: 0.9 } as const

export function Bare({ icon, label, onClick, size = 22, ...more }: { icon: IconName; label: string; onClick: () => void; size?: number; disabled?: boolean; pressed?: boolean; badge?: number }) {
  return <button type="button" className="bare" aria-label={label} aria-pressed={more.pressed} disabled={more.disabled} onClick={onClick}><Icon name={icon} size={size} />{!!more.badge && <b className="badge">{more.badge}</b>}</button>
}

export function Key({ icon, children, kind, busy, wide, ...more }: { icon?: IconName; children: ReactNode; kind?: 'main' | 'warn'; busy?: boolean; wide?: boolean; onClick?: () => void; disabled?: boolean; submit?: boolean }) {
  return <button type={more.submit ? 'submit' : 'button'} className={`key ${kind ? `key-${kind}` : ''}`} data-wide={wide} disabled={more.disabled || busy} aria-busy={busy} onClick={more.onClick}>{busy ? <i className="turn" /> : icon && <Icon name={icon} size={17} />}<span>{children}</span></button>
}

/** A page on top of others, with its name and a way back. */
export function Page({ title, about, keys, children, flat, foot }: { title: ReactNode; about?: ReactNode; keys?: ReactNode; children: ReactNode; flat?: boolean; foot?: ReactNode }) {
  const head = useRef<HTMLHeadingElement>(null)
  useEffect(() => head.current?.focus({ preventScroll: true }), [])
  return (
    <div className="page">
      <header className="bar">
        <Bare icon="back" label="Back" onClick={() => back()} />
        <div className="bar-name"><h1 ref={head} tabIndex={-1}>{title}</h1>{about && <small>{about}</small>}</div>
        {keys}
      </header>
      {flat ? children : <div className="scroll">{children}</div>}
      {foot && <footer className="page-foot">{foot}</footer>}
    </div>
  )
}

export const Group = ({ title, about, children }: { title?: string; about?: ReactNode; children: ReactNode }) => <section className="group">{title && <h2>{title}</h2>}<div className="rows">{children}</div>{about && <p className="about">{about}</p>}</section>

export function Row({ icon, mark, color, title, about, end, onClick, danger, chosen, label, more }: { icon?: IconName; /** Drawn in the place of the icon. */ mark?: ReactNode; color?: string; title: ReactNode; about?: ReactNode; end?: ReactNode; onClick?: () => void; danger?: boolean; chosen?: boolean; label?: string; /** Held for a while. */ more?: () => void }) {
  const hold = useHold(more)
  const inside = <>{mark && <span className="row-icon">{mark}</span>}{icon && <span className="row-icon" style={color ? { color } : undefined}><Icon name={icon} size={20} /></span>}<span className="row-in"><b>{title}</b>{about && <small>{about}</small>}</span>{end}{chosen !== undefined ? <span className="row-check">{chosen && <Icon name="check" size={18} />}</span> : onClick && !end && <span className="row-go"><Icon name="right" size={14} /></span>}</>
  return onClick ? <button type="button" className="row" data-danger={danger} aria-label={label} aria-current={chosen || undefined} onClick={onClick} {...hold}>{inside}</button> : <div className="row">{inside}</div>
}

/** Press and hold. The click that comes after it does not count. */
export function useHold(run?: () => void) {
  const timer = useRef(0)
  const held = useRef(false)
  if (!run) return {}
  const stop = () => clearTimeout(timer.current)
  return {
    onPointerDown: () => { held.current = false; stop(); timer.current = window.setTimeout(() => { held.current = true; native.buzz('tick'); run() }, 420) },
    onPointerUp: stop, onPointerLeave: stop, onPointerCancel: stop,
    onContextMenu: (event: { preventDefault: () => void }) => { event.preventDefault(); if (!held.current) { stop(); held.current = true; run() } },
    onClickCapture: (event: { stopPropagation: () => void; preventDefault: () => void }) => { if (held.current) { event.stopPropagation(); event.preventDefault(); held.current = false } },
  }
}

export function Toggle({ title, about, on, onChange, icon, disabled }: { title: string; about?: string; on: boolean; onChange: (on: boolean) => void; icon?: IconName; disabled?: boolean }) {
  return <button type="button" className="row" role="switch" aria-checked={on} disabled={disabled} onClick={() => { native.buzz('tick'); onChange(!on) }}>{icon && <span className="row-icon"><Icon name={icon} size={20} /></span>}<span className="row-in"><b>{title}</b>{about && <small>{about}</small>}</span><i className="switch" data-on={on}><i /></i></button>
}

export function Segments<T extends string>({ value, all, onChange, label }: { value: T; all: readonly { id: T; name: string; icon?: IconName; count?: number }[]; onChange: (value: T) => void; label: string }) {
  const id = useId()
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => { box.current?.querySelector('[aria-selected=true]')?.scrollIntoView({ inline: 'center', block: 'nearest', behavior: 'smooth' }) }, [value])
  return <div className="segments" role="tablist" aria-label={label} ref={box}>{all.map((each) => <button key={each.id} type="button" role="tab" aria-selected={each.id === value} onClick={() => onChange(each.id)}>{each.id === value && <motion.i className="segments-now" layoutId={id} transition={SPRING} />}<span>{each.icon && <Icon name={each.icon} size={16} />}{each.name}{!!each.count && <em>{each.count}</em>}</span></button>)}</div>
}

type FieldProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'onChange'> & { name: string; about?: ReactNode; value: string; onChange: (value: string) => void; bad?: string; end?: ReactNode; code?: boolean }
export function Field({ name, about, value, onChange, bad, end, code, ...more }: FieldProps) {
  const id = useId()
  return <div className="field"><label htmlFor={id}>{name}</label><div className="field-in" data-bad={!!bad} data-code={code}><input id={id} value={value} autoComplete="off" autoCorrect="off" autoCapitalize={code ? 'none' : 'sentences'} spellCheck={false} aria-invalid={!!bad} aria-describedby={bad || about ? `${id}s` : undefined} {...more} onChange={(event) => onChange(event.target.value)} />{end}</div>{(bad || about) && <p id={`${id}s`} data-bad={!!bad}>{bad || about}</p>}</div>
}
export function Area({ name, about, value, onChange, code, rows = 4, hideName, ...more }: Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'onChange'> & { name: string; about?: ReactNode; value: string; onChange: (value: string) => void; code?: boolean; hideName?: boolean }) {
  const id = useId()
  return <div className="field"><label htmlFor={id} className={hideName ? 'sr' : ''}>{name}</label><div className="field-in" data-code={code}><textarea id={id} rows={rows} value={value} autoCorrect={code ? 'off' : 'on'} autoCapitalize={code ? 'none' : 'sentences'} spellCheck={!code} {...more} onChange={(event) => onChange(event.target.value)} /></div>{about && <p>{about}</p>}</div>
}
/** A secret. It is shown only while the eye is pressed. */
export function Secret(props: Omit<FieldProps, 'end' | 'type'>) {
  const [open, setOpen] = useState(false)
  return <Field {...props} code type={open ? 'text' : 'password'} end={<Bare icon="eye" size={18} label={open ? 'Hide' : 'Show'} pressed={open} onClick={() => setOpen(!open)} />} />
}

export const None = ({ icon, title, children, keys }: { icon?: IconName; title: string; children?: ReactNode; keys?: ReactNode }) => <div className="none">{icon && <Icon name={icon} size={30} />}<h2>{title}</h2>{children && <p>{children}</p>}{keys && <div className="keys">{keys}</div>}</div>
export const Waits = ({ label = 'Loading' }: { label?: string }) => <div className="waits" role="status" aria-label={label}><i className="turn" /></div>

// What lies over a page ------------------------------------------------------------------

/** Comes up from below. Pull it down, press beside it or go back to close it. */
export function Sheet({ open, onClose, title, children, tall, whole }: { open: boolean; onClose: () => void; title: string; children: ReactNode; tall?: boolean; /** It lays out its inside by itself. */ whole?: boolean }) {
  const drag = useDragControls()
  const y = useMotionValue(0)
  const box = useRef<HTMLDivElement>(null)
  const before = useRef<Element | null>(null)
  const close = useRef(onClose)
  close.current = onClose
  useEffect(() => {
    if (!open) return
    before.current = document.activeElement
    const uncover = cover(() => close.current())
    const timer = setTimeout(() => { if (!box.current?.contains(document.activeElement)) box.current?.focus({ preventScroll: true }) }, 40)
    return () => { clearTimeout(timer); uncover(); (before.current as HTMLElement | null)?.focus?.({ preventScroll: true }) }
  }, [open])
  return createPortal(<AnimatePresence>{open && <div className="sheet-box" key="sheet">
    <motion.div className="shade" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.18 }} onClick={onClose} />
    <motion.div ref={box} className="sheet" role="dialog" aria-modal="true" aria-label={title} tabIndex={-1} data-tall={tall} style={{ y }} initial={{ y: '100%' }} animate={{ y: 0 }} exit={{ y: '100%' }} transition={SPRING} drag="y" dragControls={drag} dragListener={false} dragConstraints={{ top: 0, bottom: 0 }} dragElastic={{ top: 0, bottom: 1 }}
      onDragEnd={(_, { offset, velocity }) => { if (offset.y > 110 || velocity.y > 600) onClose(); else void animate(y, 0, SPRING) }} onKeyDown={(event) => { if (event.key === 'Escape') onClose() }}>
      <div className="sheet-head" onPointerDown={(event) => drag.start(event)}><i className="grip" /><h2>{title}</h2><Bare icon="close" label="Close" size={18} onClick={onClose} /></div>
      {whole ? children : <div className="sheet-in">{children}</div>}
    </motion.div>
  </div>}</AnimatePresence>, document.body)
}

/** A list of things to do with something. */
export interface Deed { icon: IconName; name: string; about?: string; danger?: boolean; chosen?: boolean; run: () => void }
export function Deeds({ open, onClose, title, all }: { open: boolean; onClose: () => void; title: string; all: (Deed | false | null | undefined)[] }) {
  return <Sheet open={open} onClose={onClose} title={title}><div className="rows">{all.filter((each) => !!each).map((each) => <Row key={each.name} icon={each.icon} title={each.name} about={each.about} danger={each.danger} chosen={each.chosen} end={<i />} onClick={() => { onClose(); each.run() }} />)}</div></Sheet>
}

/** Back asks first when something on this page was changed and not saved, or does what is given and leaves. What comes back from here leaves without asking. */
export function useEdits(changed: boolean, first?: () => void) {
  const place = usePlace(), depth = useRef(place.stack.length), off = useRef<() => void>(undefined)
  const on = changed && place.stack.length === depth.current
  const leave = () => { off.current?.(); back() }
  useEffect(() => { if (!on) return; const uncover = cover(() => first ? (first(), leave()) : void sure({ title: 'Leave without saving?', text: 'What you changed here is lost.', yes: 'Leave it', danger: true }).then((yes) => yes && leave())); off.current = uncover; return () => { uncover(); off.current = undefined } }, [on])
  return leave
}

// One question at a time, from anywhere.
interface Question { title: string; text?: ReactNode; yes: string; danger?: boolean; field?: { name: string; value?: string; hint?: string; code?: boolean; /** Nothing is an answer too. */ empty?: boolean }; check?: { name: string; about?: string }; answer: (value: { text: string; checked: boolean } | null) => void }
let setQuestion: ((question: Question | null) => void) | undefined
export const sure = (question: Omit<Question, 'answer'>) => new Promise<{ text: string; checked: boolean } | null>((answer) => setQuestion?.({ ...question, answer }))
export function Questions() {
  const [question, set] = useState<Question | null>(null)
  const [shown, setShown] = useState<Question | null>(null)
  const [text, setText] = useState('')
  const [checked, setChecked] = useState(false)
  setQuestion = (next) => { if (next) { setShown(next); setText(next.field?.value ?? ''); setChecked(false) } set(next) }
  // Answered once it is closed, so that going back then leaves the page and does not only close this.
  const end = (value: { text: string; checked: boolean } | null) => { const { answer } = question ?? {}; set(null); if (answer) setTimeout(() => answer(value), 0) }
  const ready = !shown?.field || !!shown.field.empty || !!text.trim()
  return <Sheet open={!!question} onClose={() => end(null)} title={shown?.title ?? ''}>{shown && <form className="stack" onSubmit={(event) => { event.preventDefault(); if (ready) end({ text: text.trim(), checked }) }}>
    {shown.text && <p className="soft">{shown.text}</p>}
    {shown.field && <Field name={shown.field.name} value={text} placeholder={shown.field.hint} code={shown.field.code} onChange={setText} autoFocus />}
    {shown.check && <div className="rows"><Toggle title={shown.check.name} about={shown.check.about} on={checked} onChange={setChecked} /></div>}
    <div className="keys keys-two"><Key wide onClick={() => end(null)}>Cancel</Key><Key wide submit kind={shown.danger ? 'warn' : 'main'} disabled={!ready}>{shown.yes}</Key></div>
  </form>}</Sheet>
}

// Numbers as dots -----------------------------------------------------------------------

/** How full something is, as a row of dots. */
export const Meter = ({ value, color = '#fff', dots = 24 }: { value: number; color?: string; dots?: number }) => {
  const on = Math.round(Math.min(1, Math.max(0, value)) * dots)
  return <i className="meter" aria-hidden="true" style={{ '--n': dots } as CSSProperties}>{Array.from({ length: dots }, (_, i) => <i key={i} data-on={i < on} style={i < on ? { background: color } : undefined} />)}</i>
}

/** What a number did lately, one column of dots for each moment. */
export function Dots({ values, most, color, label, rows = 7 }: { values: number[]; most: number; color: string; label: string; rows?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useLayoutEffect(() => {
    const draw = () => {
      const element = canvas.current
      if (!element) return
      const scale = Math.min(devicePixelRatio, 3), width = element.clientWidth, height = element.clientHeight, gap = height / rows
      if (element.width !== Math.round(width * scale)) element.width = Math.round(width * scale)
      if (element.height !== Math.round(height * scale)) element.height = Math.round(height * scale)
      const context = element.getContext('2d')!
      context.setTransform(scale, 0, 0, scale, 0, 0)
      context.clearRect(0, 0, width, height)
      const columns = Math.floor(width / gap), shown = values.slice(-columns), start = columns - shown.length
      for (let x = 0; x < columns; x++) {
        const value = x < start ? 0 : shown[x - start] / most
        const lit = x < start ? 0 : Math.max(Math.round(value * rows), value > 0 ? 1 : 0)
        for (let y = 0; y < rows; y++) {
          const on = y < lit
          context.fillStyle = on ? color : '#2b2b2b'
          context.globalAlpha = on ? 0.45 + 0.55 * ((x + 1) / columns) : 1
          context.beginPath()
          context.arc(x * gap + gap / 2, height - y * gap - gap / 2, gap * (on ? 0.32 : 0.16), 0, 7)
          context.fill()
        }
      }
    }
    draw()
    const watch = new ResizeObserver(draw)
    watch.observe(canvas.current!)
    return () => watch.disconnect()
  }, [values, most, color, rows])
  return <canvas ref={canvas} className="dots" role="img" aria-label={label} />
}
