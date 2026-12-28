#!/usr/bin/env python3
"""A model that only pretends: it speaks like an OpenAI endpoint and follows a script.

It is there to try Harnex without a key and without cost. What agents do with it is real: they
write files, run commands and start programs. Run it with:  python3 practice_model.py [port] [seconds between words]
"""
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PAUSE = float(sys.argv[2]) if len(sys.argv) > 2 else 0.02
PAGE = """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Night Owl Coffee</title>
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <main>
    <h1>Night Owl Coffee</h1>
    <p>Open from 6 PM to 4 AM, for everybody who is still up.</p>
    <ul id="menu"></ul>
    <p>Your order: <b id="total">0.00</b></p>
  </main>
  <script type="module" src="app.js"></script>
</body>
</html>
"""
STYLE = """body { margin: 0; color: #fff; background: #000; font: 18px/1.5 system-ui, sans-serif; }
main { max-width: 560px; margin: 0 auto; padding: 48px 24px; }
h1 { font-size: 44px; line-height: 1; }
li { display: flex; justify-content: space-between; padding: 16px 0; }
button { padding: 10px 18px; border: 0; border-radius: 14px; font: inherit; background: #ffd84d; }
"""
CART = """export const menu = [
  { name: 'Espresso', price: 2.5 },
  { name: 'Flat white', price: 3.8 },
  { name: 'Cold brew', price: 4.2 },
]

export function total(names) {
  return names.reduce((sum, name) => sum + menu.find((each) => each.name === name).price, 1)
}
"""
APP = """import { menu, total } from './cart.js'

const chosen = []
const list = document.querySelector('#menu')
for (const { name, price } of menu) {
  const row = document.createElement('li')
  const button = document.createElement('button')
  button.textContent = price.toFixed(2)
  button.onclick = () => { chosen.push(name); document.querySelector('#total').textContent = total(chosen).toFixed(2) }
  row.append(name, button)
  list.append(row)
}
"""
CHECK = """import { total } from './cart.js'
const got = total(['Espresso', 'Cold brew']).toFixed(2)
if (got !== '6.70') { console.error(`The total is ${got} and should be 6.70`); process.exit(1) }
console.log('The total is right')
"""
STEPS = ['Look at what is there', 'Write the page and its style', 'Add the menu and the total', 'Check that the total is right', 'Start it and show it']


def plan(now):
    return ('plan', {'steps': [{'text': text, 'state': 'done' if i < now else 'now' if i == now else 'open'} for i, text in enumerate(STEPS)]})


def site(turn):
    return [
        ('I will look at the project first, then build the page in small steps.', [plan(0), ('read', {'path': '.'})]),
        ('', [('helper', {'kind': 'look', 'title': 'Find out what is there', 'job': 'Look at the files of the project and say what there is.'}), ('helper', {'kind': 'look', 'title': 'Look for a style to follow', 'job': 'Look for colors and fonts that are used already.'})]),
        ('The project is empty, so I start fresh with plain HTML and no build step.', [plan(1), ('write', {'path': 'index.html', 'text': PAGE}), ('write', {'path': 'style.css', 'text': STYLE})]),
        ('', [plan(2), ('write', {'path': 'cart.js', 'text': CART}), ('write', {'path': 'app.js', 'text': APP}), ('write', {'path': 'check.mjs', 'text': CHECK})]),
        ('', [plan(3), ('run', {'command': 'node check.mjs'})]),
        ('The sum starts at 1 instead of 0, so every order costs one too much. I fix that.', [('edit', {'path': 'cart.js', 'edits': [{'old': '.price, 1)', 'new': '.price, 0)'}]}), ('run', {'command': 'node check.mjs'})]),
        ('', [plan(4), ('run', {'command': 'python3 -m http.server 8123 --bind 127.0.0.1', 'background': True})]),
        ('', [plan(5), ('preview', {'port': 8123, 'path': '/', 'about': 'The coffee page'}), ('remember', {'fact': 'node check.mjs checks the total of an order.'})]),
        ('The page is ready, and you can open it above.\n\n- **Menu:** three drinks, each with a button that adds it.\n- **Total:** it was one too high at first. `node check.mjs` found that, and it is fixed.\n\n| Drink | Price |\n| --- | --- |\n| Espresso | 2.50 |\n| Flat white | 3.80 |\n| Cold brew | 4.20 |\n\nIt runs on your server until you stop it.', []),
    ][min(turn, 8)]


def question(turn):
    return [
        ('', [('ask', {'question': 'Which currency should the prices have?', 'options': ['Rupees', 'US dollars', 'Euros']})]),
        ('Good, I use that everywhere.', []),
    ][min(turn, 1)]


def beyond(turn):
    return [
        ('The site needs nginx in front of it.', [('run', {'command': 'systemctl status nginx --no-pager', 'outside': True, 'why': 'To see whether nginx is there already'})]),
        ('That is how it is. Tell me when I should set it up.', []),
    ][min(turn, 1)]


def dark(turn):
    return [
        ('', [('read', {'path': 'style.css'})]),
        ('', [('edit', {'path': 'style.css', 'edits': [{'old': '#ffd84d', 'new': '#7be08f'}, {'old': 'font-size: 44px', 'new': 'font-size: 52px'}]})]),
        ('The buttons are green now, and the name is larger.', []),
    ][min(turn, 2)]


def slow(turn):
    return [('', [('run', {'command': 'for i in $(seq 1 40); do echo step $i; sleep 0.5; done'})]), ('All forty steps are through.', [])][min(turn, 1)]


def looks(turn):
    return [('', [('glob', {'pattern': '**/*'})]), ('There is nothing in it yet that I would have to respect.', [])][min(turn, 1)]


def answer(messages):
    said = [i for i, message in enumerate(messages) if message['role'] == 'user']
    text = lambda message: message['content'] if isinstance(message['content'], str) else ' '.join(part.get('text', '') for part in message['content'])
    # Only what was said last. The project may be called after coffee too.
    words = text(messages[said[-1]]).strip().lower()[-300:] if said else ''
    turn = sum(1 for message in messages[(said[-1] if said else 0):] if message['role'] == 'assistant')
    if 'title of 2 to 5 words' in words:
        return ('Night Owl coffee page' if 'coffee' in words else 'Currency for prices' if 'price' in words else 'Set up nginx' if 'nginx' in words else 'Green buttons' if 'green' in words else 'A long build'), []
    if 'look at the files' in words or 'look for colors' in words:
        return looks(turn)
    for name, run in (('coffee', site), ('price', question), ('nginx', beyond), ('green', dark), ('long build', slow)):
        if name in words:
            return run(turn)
    return ('Hello. I am only a practice model. Say something with coffee, price, nginx, green or long build.', [])


class Endpoint(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *_):
        pass

    def send(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header('content-type', 'application/json')
        self.send_header('content-length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        self.send(200, {'object': 'list', 'data': [{'id': name, 'object': 'model', 'context_length': 200000} for name in ('practice-large', 'practice-small')]})

    def do_POST(self):
        ask = json.loads(self.rfile.read(int(self.headers['content-length'])))
        if self.headers.get('authorization') != 'Bearer practice':
            return self.send(401, {'error': {'message': 'The key is not right. The practice model wants: practice'}})
        if ask.get('tool_choice') and ask['tool_choice'] != 'auto' and ask.get('tools'):
            words, calls = '', [(ask['tools'][0]['function']['name'], {})]
        elif len(ask.get('tools') or []) == 1:
            words, calls = '', [(ask['tools'][0]['function']['name'], {key: 'x' for key in ask['tools'][0]['function']['parameters'].get('properties', {})})]
        else:
            words, calls = answer(ask['messages'])
        size = len(json.dumps(ask['messages'])) // 4 + 3000
        self.send_response(200)
        self.send_header('content-type', 'text/event-stream')
        self.send_header('connection', 'close')
        self.end_headers()
        self.close_connection = True

        def part(delta, end=None, usage=None):
            body = {'id': 'x', 'object': 'chat.completion.chunk', 'model': ask['model'], 'choices': [{'index': 0, 'delta': delta, 'finish_reason': end}]}
            if usage:
                body['usage'] = usage
            self.wfile.write(f'data: {json.dumps(body)}\n\n'.encode())
            self.wfile.flush()

        try:
            time.sleep(PAUSE * 12)
            for i, word in enumerate(words.split(' ') if words else []):
                part({'content': word if i == 0 else f' {word}'})
                time.sleep(PAUSE)
            for i, (name, args) in enumerate(calls):
                text = json.dumps(args)
                part({'tool_calls': [{'index': i, 'id': f'call_{time.time_ns()}_{i}', 'type': 'function', 'function': {'name': name, 'arguments': ''}}]})
                for at in range(0, len(text), 120):
                    part({'tool_calls': [{'index': i, 'function': {'arguments': text[at:at + 120]}}]})
                    time.sleep(PAUSE / 2)
            part({}, 'tool_calls' if calls else 'stop', {'prompt_tokens': size, 'completion_tokens': len(words) // 4 + 80 * len(calls) + 20, 'prompt_tokens_details': {'cached_tokens': size * 3 // 4}})
            self.wfile.write(b'data: [DONE]\n\n')
        except OSError:
            pass


if __name__ == '__main__':
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8399
    print(f'The practice model listens on http://127.0.0.1:{port}/v1 and its key is: practice', flush=True)
    ThreadingHTTPServer(('127.0.0.1', port), Endpoint).serve_forever()
