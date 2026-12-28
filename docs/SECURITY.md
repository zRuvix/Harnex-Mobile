# What protects your server, and what does not

## The line

- The server program listens on `127.0.0.1` only. Nobody reaches it from the internet, and no port has to be opened.
- The phone comes in over SSH. Its key is made in Android's keystore and cannot be copied out of it.
- On the server that key may only do one thing: lead to port 7420. It opens no shell (`restrict`, `permitopen`, `command="/bin/false"`).
- Behind that, the phone also needs its token. The server keeps only a fingerprint of it.
- The server's SSH key is checked every time. If another machine answers at the address, the app stops and says so.
- What the app sends to set up a server is checked there by its SHA-256 before it runs.
- When the app sets up a server for you, it uses your key or password for that one login and does not keep it.

## Pairing codes

A code works once and for ten minutes. Making a new one ends the old one. Whoever gets it in that time can pair a phone, so do not send it around. `harnex devices` shows who is in.

## The phone

- The list of servers is encrypted with a key from Android's keystore. Android backups leave it out.
- The app lock asks for your finger, face or code when the app was away for a minute, and hides it in the list of recent apps.
- The app's pages come from the app itself and may load nothing from outside.
- Notifications show no contents on a locked screen.
- You can answer an agent from its notification. The phone has to be unlocked for that, and with the app lock on, the keys are not there at all. A yes is only offered when the whole command fits into the notification and it can be taken back.
- A file you share goes to the one app you choose, which can only read it. It gets no address on the internet.

## Agents

- In Plan, Ask and Auto, commands run in a sandbox: they can write in the project and temporary folders only, and cannot read `~/.ssh`, `~/.harnex` and other places where secrets are.
- Deleting, publishing, `sudo`, changing services and leaving the project are asked about, even in Auto.
- A few commands never run, whatever the mode: those that would erase the server or take Harnex itself away.
- Keys of your endpoints are not in the environment of commands of Harnex's own agent.
- **Agents of others**, like Claude Code or Codex, run as programs of your user and without this sandbox. In Auto they change files in the project by themselves, and Harnex asks before each command that does more than look. What such a program does inside itself, Harnex cannot see.
- An agent of others gets the key it needs to work, in its environment. Commands it starts can read it there.

## The browser

- It runs on your server. What you sign in to there stays signed in, in `~/.harnex/data/browser`, and agents that use the browser see your signed-in pages. Sign in only to what they may see. **Forget everything** on the first page of the browser clears it.
- Agents ask before they press or write something in it, except in Auto and Full.
- It keeps its own sandbox. On Ubuntu 24.04 getting the browser adds one rule for AppArmor that allows this, for this browser only.

## Updates

- The new server program comes with the app and is checked by its SHA-256. It first has to start beside the old one, with an empty folder, and answer. If it ends three times right after its start, the old one is put back.

## By itself

- Scheduled tasks and the queue start agents without you. They follow the mode you gave them, so a question waits for you.
- After a crash, Harnex starts a program again at most three times in ten minutes. You can turn that off under **Alerts**.

## What is left

- **Full mode has no sandbox.** An agent can then do whatever your user can. With `sudo` without a password, as on most cloud servers, that is everything.
- **In every mode, a yes is a yes.** Read what a command does before you allow it, above all with `sudo` or "always".
- **Text can mislead an agent.** A web page or a file can contain instructions. The sandbox and the questions limit what comes of it, but do not rule it out.
- **The network is open to agents,** because package managers and tests need it. What an agent can read, it could also send away.
- **Docker reaches past the sandbox.** If your user is in the `docker` group, containers can touch the whole server. Harnex asks before it starts one with mounts or special rights, but cannot see into every script.
- **Old kernels have no Landlock** (before 5.13). Harnex then asks before every command. `harnex doctor` tells you.
- **Whoever holds your unlocked phone holds your server.** That is what the app lock is for.
- **Your endpoint sees what the agents read.** Choose one you trust with your code.

## Reporting a weakness

Please do not write the details into a public issue. Open an issue that only says you found a weakness and ask for a private way to send it, without saying what it is or how it works. The newest release is the one that gets fixes.
