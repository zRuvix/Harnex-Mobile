/** Who answers, and with which model: every agent with all that it offers, in one list. */
import { motion } from 'motion/react'
import { memo, useEffect, useMemo, useRef, useState } from 'react'
import { Icon, Mark } from '../icons'
import { native } from '../native'
import { go } from '../nav'
import { nameOf, useServer } from '../store'
import type { Agent } from '../types'
import { efforts, here, optionsFor, optOf, realPick, valueOf, works, type How } from '../who'
import { Segments, Sheet, SPRING } from './Ui'

interface Choice { key: string; name: string; about?: string; chosen: boolean; run: () => void }
interface Part { id: string; name: string; icon: string; note?: string; opens?: () => void; key?: string; choices: Choice[] }
const FIRST = 14

export function Picker({ open, onClose, now, onPick, onEffort, title = 'Agent and model', only }: { open: boolean; onClose: () => void; now: How; onPick: (change: Partial<How>) => void; onEffort?: (id: string, value: string) => void; title?: string; /** Leaves out the others. */ only?: 'own' }) {
  return <Sheet open={open} onClose={onClose} title={title} tall whole>{open && <Inside onClose={onClose} now={now} onPick={onPick} onEffort={onEffort} only={only} />}</Sheet>
}

const Line = memo(function Line({ choice }: { choice: Choice }) {
  return <button type="button" className="pick-row" aria-current={choice.chosen || undefined} onClick={choice.run}><span><b>{choice.name}</b>{choice.about && <small>{choice.about}</small>}</span>{choice.chosen && <Icon name="check" size={18} />}</button>
}, (a, b) => a.choice.key === b.choice.key && a.choice.chosen === b.choice.chosen && a.choice.name === b.choice.name)

function Inside({ onClose, now, onPick, onEffort, only }: { onClose: () => void; now: How; onPick: (change: Partial<How>) => void; onEffort?: (id: string, value: string) => void; only?: 'own' }) {
  const server = useServer()!
  const [find, setFind] = useState('')
  const [at, setAt] = useState(now.agent)
  const [all, setAll] = useState<Record<string, boolean>>({})
  const list = useRef<HTMLDivElement>(null)
  const rail = useRef<HTMLElement>(null)
  const held = useRef(0)
  const away = (run: () => void) => { onClose(); run() }
  const wanted = find.trim().toLowerCase()

  const parts = useMemo(() => {
    const pick = (change: Partial<How>) => { native.buzz('tick'); onPick(change); onClose() }
    const real = only ? now.pick : realPick(server.config, now.pick)
    const own: Part = {
      id: '', name: 'Harnex', icon: 'harnex', note: server.config.endpoints.length ? undefined : 'It needs an endpoint of yours', opens: () => away(() => go({ page: 'models' })), key: server.config.endpoints.length ? 'Endpoints' : 'Add one',
      choices: server.config.endpoints.flatMap((endpoint) => endpoint.models.map((model) => ({ key: `${endpoint.id}/${model.id}`, name: nameOf(model), about: server.config.endpoints.length > 1 || (model.name && model.name !== model.id) ? `${endpoint.name}${model.name && model.name !== model.id ? `, ${model.id}` : ''}` : undefined, chosen: !now.agent && real.endpoint === endpoint.id && real.model === model.id, run: () => pick({ agent: '', options: {}, pick: { endpoint: endpoint.id, model: model.id } }) }))),
    }
    const part = (agent: Agent): Part => {
      const opt = optOf(agent, 'model'), mine = now.agent === agent.id
      const options = mine ? now.options : optionsFor(agent.id)
      const chosen = opt && valueOf(agent, opt, options)
      const page = () => away(() => go({ page: 'agent', id: agent.id }))
      if (!works(agent)) return { id: agent.id, name: agent.name, icon: agent.icon, note: agent.state === 'sign_in' ? 'Not signed in' : agent.why || 'It does not work right now', opens: page, key: agent.state === 'sign_in' ? 'Connect' : 'Look', choices: [] }
      return {
        id: agent.id, name: agent.name, icon: agent.icon, opens: page, key: 'Settings', note: agent.account?.plan || undefined,
        choices: opt?.choices.length ? opt.choices.map((each) => ({ key: each.value, name: each.name, about: each.about || (each.name !== each.value && each.value !== 'default' ? each.value : undefined), chosen: mine && each.value === chosen, run: () => pick({ agent: agent.id, options: { ...options, [opt.id]: each.value } }) }))
          : [{ key: 'usual', name: 'Its usual model', about: 'Which ones there are shows once it was used', chosen: mine, run: () => pick({ agent: agent.id, options }) }],
      }
    }
    if (only === 'own') return [own]
    const others = server.agents.filter(here)
    return [own, ...others.filter(works).map(part), ...others.filter((agent) => !works(agent)).map(part)]
  }, [server.agents, server.config.endpoints, now])

  const shown = useMemo(() => parts.map((part) => {
    if (!wanted || part.name.toLowerCase().includes(wanted)) return part
    return { ...part, choices: part.choices.filter((each) => `${each.name} ${each.about ?? ''}`.toLowerCase().includes(wanted)) }
  }).filter((part) => !wanted || part.choices.length || part.name.toLowerCase().includes(wanted)), [parts, wanted])

  // It opens where the chosen one is.
  useEffect(() => { const box = list.current!, row = box.querySelector<HTMLElement>('[aria-current]'), part = box.querySelector<HTMLElement>(`[data-part="${now.agent}"]`); const to = row ?? part; if (to) box.scrollTop = Math.max(0, to.getBoundingClientRect().top - box.getBoundingClientRect().top - 90) }, [])
  useEffect(() => { rail.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }) }, [at])
  const onScroll = () => {
    if (held.current > performance.now()) return
    const box = list.current!, top = box.getBoundingClientRect().top + 60
    let found = shown[0]?.id ?? ''
    for (const part of box.querySelectorAll<HTMLElement>('[data-part]')) { if (part.getBoundingClientRect().top <= top) found = part.dataset.part! ; else break }
    if (box.scrollTop + box.clientHeight >= box.scrollHeight - 4 && box.scrollTop > 0) found = shown.at(-1)!.id
    setAt(found)
  }
  const to = (id: string) => { native.buzz('tick'); setAt(id); held.current = performance.now() + 700; const box = list.current!, part = box.querySelector<HTMLElement>(`[data-part="${id}"]`); if (part) box.scrollTo({ top: box.scrollTop + part.getBoundingClientRect().top - box.getBoundingClientRect().top, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' }) }
  const effort = onEffort && efforts(server, now)
  return <div className="picker">
    <label className="find"><Icon name="search" size={18} /><span className="sr">Find a model or an agent</span><input value={find} placeholder="Find a model or an agent" autoCapitalize="none" autoCorrect="off" onChange={(event) => { setFind(event.target.value); if (list.current) list.current.scrollTop = 0 }} />{find && <button type="button" className="bare" aria-label="Clear" onClick={() => setFind('')}><Icon name="close" size={15} /></button>}</label>
    <div className="picker-in">
      {!only && <nav className="picker-rail" ref={rail} aria-label="Agents">{shown.map((part) => <button key={part.id} type="button" aria-label={part.name} aria-current={part.id === at || undefined} data-dim={!part.choices.length} onClick={() => to(part.id)}>{part.id === at && <motion.i layoutId="picker-at" transition={SPRING} />}<Mark icon={part.icon} name={part.name} size={24} /></button>)}<button type="button" aria-label="More agents" onClick={() => away(() => go({ page: 'agents' }))}><Icon name="plus" size={20} /></button></nav>}
      <div className="picker-list" ref={list} onScroll={onScroll}>
        {shown.map((part) => { const few = wanted || all[part.id] ? part.choices : part.choices.filter((each, i) => i < FIRST || each.chosen); return <section key={part.id} data-part={part.id} aria-label={part.name}>
          <header><h3>{part.name}</h3>{part.note && <small>{part.note}</small>}{part.opens && <button type="button" onClick={part.opens}>{part.key}</button>}</header>
          {few.map((choice) => <Line key={choice.key} choice={choice} />)}
          {few.length < part.choices.length && <button type="button" className="pick-row pick-more" onClick={() => setAll({ ...all, [part.id]: true })}><span><b>All {part.choices.length} models</b></span><Icon name="down" size={14} /></button>}
        </section> })}
        {!shown.length && <p className="soft" style={{ padding: '28px 8px', textAlign: 'center' }}>Nothing is called that.</p>}
      </div>
    </div>
    {effort && <footer className="picker-foot"><small>How hard it thinks</small><Segments label="How hard it thinks" value={effort.now} onChange={(value) => { native.buzz('tick'); onEffort!(effort.id, value) }} all={effort.all} /></footer>}
  </div>
}
