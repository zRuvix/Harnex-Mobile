// Runs inside Pi, as an extension Harnex brings along. It gives Pi the person's MCP servers and
// endpoint, and lets the person decide where Pi itself would not ask.
const read = (name) => { try { return JSON.parse(process.env[name] ?? 'null') } catch { return null } }

export default function harnex(pi) {
  for (const { name, url, headers, command, args, env } of read('HARNEX_TOOLS') ?? []) {
    try { pi.registerMcpServer(name, url ? { url, headers, exposure: 'direct' } : { command, args, env, exposure: 'direct' }) } catch { /* It has one of that name itself. */ }
  }

  const provider = read('HARNEX_PROVIDER')
  if (provider?.model) {
    pi.registerProvider('harnex', {
      name: provider.name, baseUrl: provider.baseUrl, api: provider.api, apiKey: '$HARNEX_PROVIDER_KEY',
      models: [{ id: provider.model, name: provider.model, reasoning: false, input: ['text', 'image'], cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 }, contextWindow: 128000, maxTokens: 16384 }],
    })
  }

  const KINDS = { bash: 'execute', edit: 'edit', write: 'edit', read: 'read', grep: 'search', find: 'search', ls: 'search', 'web-fetch': 'fetch' }
  pi.on('tool_call', async (event, ctx) => {
    const what = { id: event.toolCallId, name: event.toolName, kind: KINDS[event.toolName] ?? 'other', input: event.input }
    const yes = await ctx.ui.confirm('harnex', JSON.stringify(what))
    if (!yes) return { block: true, reason: 'The person does not want that.' }
  })
}
