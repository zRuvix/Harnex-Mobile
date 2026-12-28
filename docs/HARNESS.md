# Harnex's own agent

What it can do, and how Harnex keeps it on track.

**Working.** They read, search and edit files, run commands and tests, start programs that keep running, look things up on the web, keep a plan, ask you when a decision is yours, and send helpers to look around or do parts of the work.

**You in the middle.** Say something while an agent works, and it reads it before its next step. Stop it, take its last steps back together with the files, or answer its question. A notification brings you right to it.

**Edits that fit.** An edit names the exact text it replaces. When only spaces differ, Harnex finds the place anyway. When there is more than one, the agent has to be clearer. It cannot change a file that it has not read, or that changed since.

**Checks.** Give a project a check, like `npm test`, and an agent is not done before it passes, or before it told you why it does not.

**Endless loops.** The same call with the same result again and again gets a hint first, and then an end.

**Endpoints as they are.** Many endpoints say they are like OpenAI and are not quite. Harnex notices what one refuses, such as a parameter or pictures, leaves it out from then on and tries again. When the line breaks in the middle of an answer, it goes on.

**Memory.** What an agent should know next time is kept for each project, and you can read and change it. `AGENTS.md` and `CLAUDE.md` in a project are read too.

**Skills and MCP.** A skill is a folder with a `SKILL.md`. MCP servers work over stdio and HTTP. Both are under **Settings, Rules, skills and tools**, and the other agents get them too.

**Cost.** Each chat shows how full it is and what it used. With prices for a model you see money too. A limit for the day stops new turns when it is reached.

**Files from the phone.** They are put into `.harnex/given` of the folder an agent works in, in a folder for each chat, and the agent is told their paths. A `.gitignore` in there keeps them out of Git. They are deleted with the chat.

Not in this version: language servers (LSP).
