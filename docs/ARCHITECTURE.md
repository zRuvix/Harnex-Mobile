# How it is built

```
 phone                                             your server
┌──────────────────────────────┐                  ┌───────────────────────────────────────────┐
│ app/      pages in a WebView │                  │ sshd (port 22, the only open one)         │
│   ▲  window.HarnexNative     │                  │   │ may only lead to 127.0.0.1:7420       │
│   ▼                          │   one SSH line   │   ▼                                       │
│ android/  Core, Link, Vault  │ ───────────────► │ harnex serve                              │
│   keys in Android's keystore │                  │   ├ /ws      questions, answers, events   │
│   Door: 127.0.0.1:port       │                  │   └ /tunnel  web pages of your projects   │
└──────────────────────────────┘                  │   harness ─► tools ─► sandbox ─► project  │
                                                  │      └────► your endpoint                 │
                                                  └───────────────────────────────────────────┘
```

Everything that matters lives on the server. The phone shows it and may be gone for hours: when it comes back, it asks for what is new since then.

## `server/crates`

| Crate | What it does |
|---|---|
| `models` | Speaks with endpoints: OpenAI chat and responses, Anthropic messages. Streams, tries again, and learns what an endpoint does not take |
| `sandbox` | Landlock and seccomp around commands of agents |
| `tools` | Reading, exact editing with a careful fallback, search, shell, programs in the background, web pages, and the rules for what is dangerous |
| `browser` | A Chromium for agents and for the person: pages as text, pictures as they change, fingers and keys |
| `agents` | The 21 other agents: getting them, signing in, how each one starts, what is left of its plan, and the Agent Client Protocol most of them speak |
| `harness` | The loop itself: chats, turns, modes, questions, helpers, memory, skills, MCP, checkpoints, usage, the queue, scheduled tasks, other agents in a chat, going on after a restart |
| `host` | The machine: numbers, processes, ports, services, logs, files, Git, terminals |
| `server` | The `harnex` program: WebSocket, phones, pairing, installer, alerts, updates |

## How a turn goes

1. What you say is written to disk first, then the turn begins.
2. The model gets the instructions, your rules, the project's memory and `AGENTS.md`, and the chat so far. When the chat grows too long, it is summed up.
3. It asks for tools. Reading goes on side by side, changes one after the other. Each one passes `allow.rs`, which knows the mode, and runs in the sandbox.
4. Before the first change of a turn, the project is saved in a Git store of its own, outside your repository.
5. When the model says it is done and files changed, the project's own check runs. A failure goes back to the model.
6. You are told, on the screen or by a notification.

If the server restarts in the middle, the turn goes on by itself, at most twice in half an hour. An agent that repeats itself without getting anywhere is stopped.

## Where things are kept

```
~/.harnex/bin/harnex          the program
~/.harnex/data/config.json    endpoints without keys, models, limits
~/.harnex/data/secrets.json   the keys, readable only by you
~/.harnex/data/devices.json   phones, with a fingerprint of their token
~/.harnex/data/chats/         each chat, one line for each thing that happened
~/.harnex/data/copies/        the state of projects before changes, and the folders of chats without one
~/.harnex/data/browser/       what the browser keeps, like what you are signed in to
~/.harnex/tools/              the agents, and the Node.js they run on
~/projects/                   your projects
```

There is no database, so a backup is a copy of `~/.harnex/data` and `~/projects`.

## The opening

`Opening.java` draws one moment of it on any canvas and knows nothing of Android's life cycle. `Splash.java` shows it on a surface with a thread of its own while `MainActivity` makes the pages. The ribbon is `res/raw/ribbon.bin`: the two edges of the shape in `brand/icon.svg`, pair by pair. `android/tests/phone/run.sh opening` compares it with the icon, and with `-Dframes=FOLDER -Dbehind=PICTURE` it keeps every picture.
