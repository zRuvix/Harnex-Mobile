# What the phone and the server say to each other

The server listens on `127.0.0.1:7420` only. The phone gets there through SSH (`direct-tcpip`).

## Pairing

`harnex pair` makes 16 random bytes. From them come a word and an SSH key that works for some minutes. The code holds: a version, the SHA-256 of the server's SSH key, the random bytes, the ports, the user, the addresses, the name, and a checksum. It is written in Crockford's base32 after `HX1`, so O and 0, or I and 1, do not matter.

1. The phone connects to the address and checks the server's SSH key against the code. A machine with another key gets nothing.
2. It logs in with the passing key, which may only lead to port 7420.
3. It makes its own key in Android's keystore and sends the word and the public half.
4. The server compares the word, removes the passing key, lets the new key in and answers with a token. The code is used up. After five wrong words it is used up too.

## `/ws`

Text frames with JSON. A question is `{"i": 1, "m": "method", "p": {…}}`, its answer `{"i": 1, "r": …}` or `{"i": 1, "e": {"code", "message"}}`. Events have `ev` in place of `i`.

The first message has to be `auth` with `device` and `token`, or `pair`. Its answer holds the whole state. A request from a web page (one with an `Origin`) is refused.

Methods: `state`, `on`, `off`, `news`, `chat.*`, `give.*`, `project.*`, `changes*`, `git*`, `github.*`, `file*`, `server*`, `service*`, `term.*`, `app.*`, `config.set`, `secret.set`, `endpoint.*`, `usage`, `agents`, `agent.*`, `queue.*`, `schedule.*`, `view.*`, `updates`, `skill*`, `device*`, `pair.new`, `ping`. They are all in `server/crates/server/src/rpc.rs`, and what they carry is in `app/src/types.ts`.

Chats, the pictures of the browser, logs, terminals and the numbers of the server are only sent while someone looks at them (`on`). `chat.say` takes a name in `once`, so that a message sent twice over a bad line is said once.

A file for a message goes ahead of it: `give.piece` takes `id`, `from`, `data` and `size`, and answers how much of it is there. A piece that comes twice does no harm, and after a break the phone goes on from that answer. `chat.say`, `chat.new`, `queue.add` and `schedule.set` then name the files by `id`, `name` and `size`. What is never used is deleted after three days.

## `/tunnel?port=N`

An HTTP upgrade to `harnex-tunnel`, with `Authorization: Bearer <device>.<token>`. After that the bytes go to port N on the server. On the phone, `Door` offers that on a port of its own, and only the app's own preview gets through.
