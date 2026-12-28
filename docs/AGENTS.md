# The agents

Harnex has an agent of its own, for any endpoint. Beside it, it runs 21 agents of others. In the app: **Settings, Agents**. Press **Get it**, then **Sign in**. A sign-in opens in a terminal in the app: open the page it shows, sign in there, and enter the code where it asks for one. When a page wants to come back to `localhost`, press **The page did not open** and paste its address.

Each one can work with its own account and plan, with a key, or with one of your endpoints, where it can do that.

| Agent | Maker | Its account | A key | Your endpoint | Tried here |
|---|---|---|---|---|---|
| Claude Code | Anthropic | yes | yes | Anthropic | did a task |
| Codex | OpenAI | yes | yes | OpenAI Responses | did a task |
| OpenCode | SST | several | | OpenAI, Anthropic | did a task |
| Pi | Earendil | several | | OpenAI, Anthropic, Responses | did a task |
| GitHub Copilot | GitHub | yes | yes | OpenAI, Anthropic, Responses | did a task |
| Qwen Code | Alibaba | | yes | OpenAI, Anthropic | did a task |
| Kilo Code | Kilo | several | | OpenAI, Anthropic | did a task |
| Goose | Agentic AI Foundation | several | | OpenAI, Anthropic | did a task |
| Command Code | Command Code | yes | yes | | starts, needs a sign-in |
| Gemini CLI | Google | | yes | | starts, needs a key |
| Factory Droid | Factory | yes | yes | | starts, needs a sign-in |
| Cline | Cline | yes | | | starts, needs a sign-in |
| Augment | Augment Code | yes | | | starts, needs a sign-in |
| Qoder | Qoder | yes | | | starts, needs a sign-in |
| Mistral Vibe | Mistral | | yes | | starts, needs a key |
| Kimi Code | Moonshot AI | yes | | | starts, needs a sign-in |
| Antigravity | Google | yes | yes | | not tried |
| Grok Build | xAI | yes | yes | OpenAI, Responses | not tried |
| Cursor | Cursor | yes | yes | | not tried |
| Kiro | Amazon | yes | | | not tried |
| Junie | JetBrains | yes | yes | | not tried |

"Did a task" means that it wrote a file in a project, with a practice model in place of a real one. The five that were not tried could not be downloaded where Harnex was built. How they are got and started comes from their makers' own pages.

No agent was tried with a real account.

On Ubuntu 24.04 for Arm, like Oracle's free servers have, in a virtual machine: Claude Code, Codex, OpenCode, GitHub Copilot and Goose were got and did the same task. Factory Droid, Cline, Augment and Mistral Vibe were got there too. The others that come from npm were not got there. Their makers publish them for Arm, or for every processor.

## What to know

- **Antigravity:** Google does not support other apps that use it with a personal Google account, and says it may suspend the account. A Gemini key is the safe way.
- **Gemini CLI:** Google ended its sign-in with a personal account. It needs a key.
- Agents of others run without Harnex's sandbox. In Auto they change files in the project by themselves, and Harnex asks before each command that does more than look. In Full they do everything.
- Most are kept in `~/.harnex/tools`, together with a Node.js of their own, and removing one in the app takes it from there. Antigravity, Grok Build, Cursor, Goose, Kiro and Junie come with their makers' own installers, which choose the place, often `~/.local/bin`. A program you installed yourself is used where it is, and Harnex does not change it.
- An agent keeps its sign-in where it always does, like `~/.claude` or `~/.codex`. Harnex does not read or copy it.

## What is left of a plan

Harnex asks the agent itself, and shows what it answers: how much of each limit is left, when it is full again, and which account and workspace it is for. Codex on a company plan can have four at once: five hours, a week, what the workspace lets you spend, and its credits. The lowest one stops the work first. The answer counts for three minutes, and **Ask again** asks at once. Where an agent does not tell it, the app says so and shows no figure. Tokens are counted for every agent that reports them.
