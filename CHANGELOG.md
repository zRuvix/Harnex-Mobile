# What changed

## 1.3.0, Dec 28 2026

- **One place for the agent and the model:** the button where you write. The row of agents above it is gone. In a chat that goes on, a new choice gives the next answer, and the app says so when one is being written. Choosing another agent while one works asks first, then stops it and goes on.
- **Chats by project in a dropdown,** with how many chats each has and which ones are at work. With more than eight projects it has a search. New chats start in the project you are looking at.
- **Plans show what is left,** like the pages of OpenAI and the others do, and not what was used. For ChatGPT Business and Enterprise, the limit your workspace gives you and its credits are shown too; they were missing before. The account and the workspace stand above the numbers. A number whose time is over, or of another account, is not shown as if it were true.
- What was chosen for a chat (model and how hard it thinks) is the start of the next one everywhere. How freely an agent works counts for one chat only.
- Going back from the queue or a schedule gives the words, pictures and files back to the chat they came from. Other pages ask before they lose what you changed.
- A task in the queue keeps its place when you change it.
- "What was changed" works for chats without a project.
- One way to each thing: alerts, updates, phones and servers are on the Server page, everything about agents is in the settings.
- Clearer names: "Rules, skills and tools" was "One setup for all", "Freedom and limits" was "How they work".
- A new skill cannot replace another one with the same name by accident.

## 1.2.0, Dec 28 2026

- Files of any kind can be added to a message: to a chat with or without a project, in the queue, and for scheduled tasks. They are sent while you still write, go on where they stopped after the connection broke, and every agent gets them by their path. They stay out of Git, in `.harnex/given` of the folder the agent works in, and go with the chat.
- The plus where you write has Files, Pictures, Skills and New chat, also in a chat that is under way. Pictures and files now also go along when a task is put in the queue or on a schedule.
- Sending files on the Files page waits for the connection too, and asks before it replaces one.
- Skills are named to every agent with the place they are written in, so agents that know no skills can use them.
- A new opening: the ribbon of the logo is drawn in one line, and one flies through its upper loop into the app. It has a thread of its own, so loading the pages does not make it stutter. With animations turned off in Android, the app opens without it.
- `brand/icon-animated.svg`: the logo drawing itself, as one file.

## 1.1.0, Dec 28 2026

- **21 agents on your server.** Claude Code, Codex, Antigravity, Grok Build, Cursor, OpenCode, Pi, Command Code, Gemini CLI, GitHub Copilot, Qwen Code, Kilo Code, Factory Droid, Cline, Augment, Qoder, Mistral Vibe, Goose, Kimi Code, Kiro and Junie, beside Harnex's own. Get them, sign in, see who is connected, turn each on or off.
- **Usage and plans.** Tokens and cost for each agent. What is left of a plan, where the agent tells it.
- **Chats without a project.** One chat page for everything, with a dropdown for the project. All older chats are under **Chats**.
- **A new way to choose a model.** All agents and models in one list, with a search and a rail of logos.
- **New places at the bottom.** Home, Chats, Projects, Browser, Server. Canvas is gone.
- **New projects in three steps:** empty, from GitHub, from a Git address, or a folder that is there.
- **A browser on your server** that you move from the phone. Watch what an agent does in it and take over.
- **Updates.** The new server program has to start and answer before it takes over. If it fails later, the old one comes back by itself. You can also go back.
- **Scheduled tasks and a queue.**
- **Alerts** for a full disk, full memory and crashes, and crashed programs are started again.
- **Another agent in the middle of a chat.** It hears what was said before.
- **After a limit,** the chat goes on by itself when the plan has room again.
- **One setup for all agents:** the same rules, skills and MCP servers.
- **Answer from the notification:** Yes, No or in your own words.
- **Any agent's own program,** live in a terminal.
- **Share a file** from the server with another app on the phone.
- The new Harnex icon.

## 1.0.1, Dec 27 2026

- **Setting up a server works on slow lines.** The SSH library's compression damaged what was sent whenever the line was slower than the phone. It is off now, for everything that goes over SSH.
- Harnex is sent in pieces. The server says what arrived, a piece that is not whole goes again, and after a broken line it goes on where it was. The app shows how far it is.
- When a connection fails, the app says what to check, with the address and the port.
- The live log of the server and its services shows its lines. In 1.0.0 it closed at once on servers with systemd.
- Tried on Ubuntu 24.04 for Arm with systemd, in a virtual machine.

## 1.0.0, Dec 27 2026

The first version.
