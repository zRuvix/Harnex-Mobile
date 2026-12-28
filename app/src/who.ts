/** Who a chat is with: Harnex's own agent, whose id is empty, or one of the others on the server. */
import { useSyncExternalStore } from 'react'
import { modelOf, nameOf } from './store'
import type { Agent, Config, Effort, Mode, Opt, Pick, Whole } from './types'
import { EFFORTS } from './words'

/** Everything that decides how a chat is answered. */
export interface How { agent: string; options: Record<string, string>; pick: Pick; mode: Mode; effort: Effort }

export const HARNEX = { id: '', name: 'Harnex', icon: 'harnex' }
export const whoOf = (server: Whole | null, id: string): { id: string; name: string; icon: string } => (id ? server?.agents.find((each) => each.id === id) ?? { id, name: id, icon: id } : HARNEX)
export const agentOf = (server: Whole | null, id: string) => server?.agents.find((each) => each.id === id)
export const hasModel = (server: Whole) => server.config.endpoints.some((endpoint) => endpoint.models.length)
/** It can be talked to. One that was never looked at may be fine, so it is not left out. */
export const works = (agent: Agent) => agent.state === 'ready' || agent.state === 'unknown'
export const here = (agent: Agent) => agent.state !== 'missing' && agent.state !== 'off'

export const optOf = (agent: Agent | undefined, kind: Opt['kind']) => agent?.options.find((each) => each.kind === kind)
/** What is chosen there: in this chat, for this agent in the settings, or what it does by itself. */
export const valueOf = (agent: Agent, opt: Opt, options: Record<string, string>) => { const value = options[opt.id] ?? agent.hired.options?.[opt.id]; return value !== undefined && opt.choices.some((each) => each.value === value) ? value : opt.value }
export const choiceOf = (agent: Agent, opt: Opt, options: Record<string, string>) => { const value = valueOf(agent, opt, options); return opt.choices.find((each) => each.value === value) }

export function modelName(server: Whole | null, how: Pick2, before = '') {
  if (!server) return ''
  if (!how.agent) { const model = modelOf(server.config, realPick(server.config, how.pick)); return model ? nameOf(model.model) : 'Choose a model' }
  const agent = agentOf(server, how.agent), opt = optOf(agent, 'model')
  if (agent && opt) {
    const choice = choiceOf(agent, opt, how.options)
    // "Default" says nothing. What stands behind it is in the words next to it: `Opus 5.5 · Most capable`.
    const real = choice?.value === 'default' ? choice.about?.split(' · ')[0].trim() : ''
    return (real && real.length < 32 && !/\.$/.test(real) ? real : choice?.name.replace(' (recommended)', '')) || agent.name
  }
  if (agent?.hired.way === 'endpoint' && agent.hired.endpoint.model) return agent.hired.endpoint.model.split('/').pop()!
  return before || agent?.name || how.agent
}
/** The model a chat had may be out of the settings since. The server goes on with the usual one then. */
export const realPick = (config: Config, pick: Pick) => (modelOf(config, pick) ? pick : config.pick)
type Pick2 = Omit<How, 'mode' | 'effort'>

/** How hard it thinks, as this agent calls it. */
export function efforts(server: Whole | null, how: How): { id: string; all: { id: string; name: string }[]; now: string } | null {
  if (!how.agent) return { id: '', all: EFFORTS.map(({ id, name }) => ({ id, name })), now: how.effort }
  const agent = agentOf(server, how.agent), opt = optOf(agent, 'effort')
  return agent && opt && opt.choices.length > 1 ? { id: opt.id, all: opt.choices.map((each) => ({ id: each.value, name: each.name })), now: valueOf(agent, opt, how.options) } : null
}

/** What was used last is what the next chat starts with. */
export function lastHow(server: Whole): How {
  const { config } = server
  let agent = localStorage.getItem('agent') ?? config.agent ?? ''
  const usable = (id: string) => (id ? !!server.agents.find((each) => each.id === id && here(each)) : hasModel(server))
  if (!usable(agent)) agent = usable('') ? '' : server.agents.find(works)?.id ?? ''
  // What was chosen for Harnex itself counts until the usual ones are changed in the settings.
  const own = read<{ from?: string; pick?: Pick; effort?: Effort }>('own'), mine = own.from === usual(config) ? own : {}
  return { agent, options: optionsFor(agent), pick: mine.pick && modelOf(config, mine.pick) ? mine.pick : config.pick, mode: config.mode, effort: mine.effort ?? config.effort }
}
const usual = (config: Config) => JSON.stringify([config.pick, config.effort])
const read = <T extends object>(name: string): T => { try { return JSON.parse(localStorage.getItem(name) ?? '{}') } catch { return {} as T } }
let kept = 0
const hears = new Set<() => void>()
/** Every page that starts something new shows what was chosen last, wherever that was. */
export const useKept = () => useSyncExternalStore((run) => { hears.add(run); return () => hears.delete(run) }, () => kept)
export const optionsFor = (agent: string): Record<string, string> => read(`options:${agent}`)
/** Not how freely it works: that is given to one chat, and never carried into the next by itself. */
export function keepHow(server: Whole, how: How) {
  localStorage.setItem('agent', how.agent)
  if (how.agent) localStorage.setItem(`options:${how.agent}`, JSON.stringify(how.options))
  else localStorage.setItem('own', JSON.stringify({ from: usual(server.config), pick: how.pick, effort: how.effort }))
  kept++; hears.forEach((run) => run())
}
