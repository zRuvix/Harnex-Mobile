<p align="center">
  <img src="brand/icon.svg" alt="Harnex Mobile logo" width="104" height="104">
</p>

<h1 align="center">Harnex Mobile</h1>

<p align="center">
  Coding agents that work on your own server, and an Android app to lead them.<br>
  You need a phone and a Linux server. No laptop.
</p>

<p align="center">
  <a href="https://github.com/zRuvix/Harnex-Mobile/releases/latest"><img src="https://img.shields.io/github/v/release/zRuvix/Harnex-Mobile?color=f0461f&label=release" alt="Latest release"></a>
  <a href="https://github.com/zRuvix/Harnex-Mobile/actions/workflows/build.yml"><img src="https://github.com/zRuvix/Harnex-Mobile/actions/workflows/build.yml/badge.svg?branch=main" alt="Build status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-white" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/Android-8.0%2B-white" alt="Android 8.0 or newer">
  <img src="https://img.shields.io/badge/server-Linux%20arm64%20%7C%20x86__64-white" alt="Linux server, arm64 or x86_64">
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#features">Features</a> ·
  <a href="#security">Security</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<table>
  <tr>
    <td><img src="docs/images/agent-at-work.png" alt="An agent built a page, fixed a mistake and offers to open it"></td>
    <td><img src="docs/images/approval.png" alt="An agent asks before it runs a command"></td>
    <td><img src="docs/images/models.png" alt="Choosing an agent and a model"></td>
    <td><img src="docs/images/agents.png" alt="The agents on the server"></td>
  </tr>
  <tr>
    <td><img src="docs/images/browser.png" alt="The browser that runs on the server"></td>
    <td><img src="docs/images/server.png" alt="Processor, memory, network and disk of the server"></td>
    <td><img src="docs/images/plans.png" alt="What is left of a plan"></td>
    <td><img src="docs/images/add.png" alt="Adding files, pictures and skills to a message"></td>
  </tr>
</table>

Harnex Mobile puts a small Rust program on your server. It runs the agents, keeps every chat and goes on when your phone is locked, offline or off. The app connects to it over SSH, so no other port has to be opened and there is no service of ours in between.

Use agents you know, like Claude Code, Codex and OpenCode, with the plan or the key you have. Or use Harnex's own agent with any endpoint that speaks like OpenAI or Anthropic.

## Features

- **21 agents, one app.** Get them, sign in, turn each on or off, and give all of them the same rules, skills and MCP servers. [The list](docs/AGENTS.md) says how each one signs in and which were tried.
- **Harnex's own agent,** for any OpenAI or Anthropic style endpoint: exact edits, search, shell, web, helpers, memory, checks and a sandbox. [How it works](docs/HARNESS.md).
- **Change your mind in the middle.** Switch the model or the agent in a chat that goes on. The next one hears what was said.
- **You stay in charge.** Four modes from planning to full access, questions before risky steps, answers right from the notification, and every change can be undone.
- **Projects and Git.** Files, diffs, commits, branches, push and pull, and programs that keep running.
- **Files, pictures and skills** in a message. Large files go on by themselves after the connection broke.
- **A browser on the server** that you and the agents can use. Watch what an agent does and take over.
- **Work that starts without you.** A queue, scheduled tasks, and chats that go on when a plan's limit is over.
- **The whole server.** Live numbers, terminal, files, logs, services, processes, ports, and alerts when something is wrong.
- **Usage and plans.** Tokens and cost for each agent, and what is left of a plan where the agent tells it.
- **Safe updates.** The app brings the new server program along. It has to work before the old one goes.

## Install

You need:

- a phone with **Android 8.0** or newer,
- a **Linux server** (arm64 or x86_64) that you reach over SSH, for example an Oracle Cloud, Hetzner or DigitalOcean machine. Ubuntu 24.04 is what it was tested on,
- its address, the user name (`ubuntu` on most Ubuntu images) and your private key file or password.

### From the phone

1. Download **`Harnex-Mobile-1.3.0.apk`** from the [latest release](https://github.com/zRuvix/Harnex-Mobile/releases/latest) and open it. Android asks once whether your browser may install apps.
2. Press **Set up my server** and enter the address, the user and the key.
3. Compare the fingerprint the app shows and press **Yes, go on**. The app puts Harnex on the server by itself.
4. Press **Choose an agent**, get one and sign in. Or press **Add an endpoint** for Harnex's own agent.
5. Say something on **Home**.

### With a code from the server

If you would rather not give the app your key, install Harnex in a terminal on the server:

```sh
curl -LO https://github.com/zRuvix/Harnex-Mobile/releases/download/v1.3.0/harnex-server.tar.gz
tar xzf harnex-server.tar.gz
./harnex-server/install.sh
```

It prints a code that begins with `HX1`. In the app, press **I have a code** and paste it. The code works once and for ten minutes.

### Check your download

`SHA256SUMS` in the release has the checksums of both files:

```sh
sha256sum --ignore-missing -c SHA256SUMS
```

Every release APK is signed with the same certificate. Its SHA-256 is:

```
33d2504783e6fbdde7869306bf75dccfadeda7d8da92bb18082311c743a88664
```

### Update

Install the new APK over the old one, then press **Update the server** in the app. Chats, projects and settings stay.

## How much an agent may do

You choose it for each chat.

| Mode | What happens |
|---|---|
| **Plan** | It reads and suggests, and changes nothing |
| **Ask first** | It asks before each change and each command |
| **Auto** | Harnex's own agent works freely inside the project, in a sandbox, and asks before it deletes, publishes, uses `sudo` or leaves the project. Other agents change files in the project freely and ask before each command that does more than look |
| **Full access** | It does everything without asking. Only for servers you could lose |

## Security

A phone that controls a server is a key to that server. Please read [docs/SECURITY.md](docs/SECURITY.md) before you use it for anything important. In short:

- The server program listens on `127.0.0.1` only. The phone comes in over SSH with a key made in Android's keystore, and that key can only reach Harnex.
- The server's own SSH key is checked every time.
- Keys of your endpoints stay on the server and never come back to the phone.
- Commands of Harnex's own agent run in a sandbox (Landlock and seccomp). **Agents of others run without it,** with the rights of your user.
- In **Full access** nothing holds an agent back.
- Lost the phone? Run `harnex devices remove ID` on the server.

Found a weakness? See [how to report it](docs/SECURITY.md#reporting-a-weakness).

## On the server

```sh
harnex status              # is it running?
harnex doctor              # what is wrong?
harnex pair                # a code for another phone
harnex devices             # which phones may come in
harnex devices remove ID   # shut one out
harnex uninstall           # take it away. With --all, its chats and settings too
```

Everything of Harnex is in `~/.harnex`. Projects are ordinary folders in `~/projects`.

## What was tested, and what was not

Harnex Mobile is young. This is where it stands with 1.3.0.

**Tested**

- Setup over SSH, pairing with a code, removed phones, broken connections and restarts in the middle of work.
- Updating a server from the version before, going back, and an update that fails and is undone by itself.
- Ubuntu 24.04 on x86_64, and on arm64 in a virtual machine.
- 16 of the 21 agents install and start. Eight of them did a whole task, with a practice model in place of a real one.
- The pages from 320 to 393 points wide, with automatic accessibility checks (WCAG 2.2 AA) on the main ones.
- The Android code on a simulated Android 14.

**Not tested yet**

- Version 1.3.0 on a range of real phones.
- The agents with real accounts and plans. The figures for plans were only seen with made-up answers.
- Antigravity, Grok Build, Cursor, Kiro and Junie, which could not be downloaded where Harnex was built.

If something does not work, please [open an issue](https://github.com/zRuvix/Harnex-Mobile/issues) with the output of `harnex doctor`. Look through it first and take out what is private, like addresses.

## Build from source

Everything builds on Ubuntu 24.04, without Android Studio or Gradle. [docs/DEPLOY.md](docs/DEPLOY.md) has the packages and the commands.

| Folder | What it is |
|---|---|
| [`server/`](server) | The program for the server, in Rust: agents, tools, sandbox, models, terminal, files, Git, pairing |
| [`app/`](app) | The pages of the app, in React and TypeScript |
| [`android/`](android) | The Android side, in Java: SSH, keys, notifications, lock |
| [`deploy/`](deploy) | The installer that goes into `harnex-server.tar.gz` |
| [`docs/`](docs) | [Architecture](docs/ARCHITECTURE.md), [agents](docs/AGENTS.md), [harness](docs/HARNESS.md), [protocol](docs/PROTOCOL.md), [security](docs/SECURITY.md), [building](docs/DEPLOY.md) |
| [`tests/`](tests) | Practice model servers, for trying everything without a real key |
| [`tools/`](tools) | Scripts that build and pack the server program |

The builds in the Actions tab are test builds. They are signed with a throwaway key and cannot update an app from the releases page.

## Contributing

Issues and pull requests are welcome.

1. For anything larger than a fix, open an issue first, so that we agree on the way.
2. Run `cargo test` in `server/` and `npm run build` in `app/` before you send it.
3. Keep changes small, and say what a person sees before and after.
4. Never put keys, tokens or addresses of real servers into code, tests or screenshots.

## License

Harnex Mobile is released under the [MIT License](LICENSE), copyright (c) 2026 zRuvix.

That covers Harnex's own code. The libraries, fonts and icons it is built with keep their own licenses, which are in [LICENSES.txt](LICENSES.txt) and in the app under **About**. The names and logos of the agents and of their makers belong to their owners. They only say which program is which, are not covered by the MIT License, and do not mean that their owners support or endorse this project.
