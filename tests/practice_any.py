#!/usr/bin/env python3
"""A model that only pretends, in the three languages that coding agents speak: OpenAI's Chat
Completions and Responses, and Anthropic's Messages. When it is told to make a file, it picks the
tool for that from what the agent offers, so each real agent does the work with tools of its own.

Run it with:  python3 practice_any.py [port]     Its key is: practice
"""
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SHELLS = ('bash', 'shell', 'exec_command', 'run_shell_command', 'local_shell', 'execute', 'shell_command', 'terminal', 'run_in_terminal', 'run_terminal_cmd', 'run_command')


def pick(tools):
    """Which tool runs a command, and what goes in."""
    for want in SHELLS:
        for name, schema in tools:
            if name.lower().split('.')[-1] == want:
                return name, schema
    return next(((name, schema) for name, schema in tools if 'command' in (schema.get('properties') or {}) or 'cmd' in (schema.get('properties') or {})), (None, None))


def fill(schema, command):
    out = {}
    for name, kind in (schema.get('properties') or {}).items():
        if name in ('command', 'cmd', 'script'):
            out[name] = ['bash', '-lc', command] if kind.get('type') == 'array' else command
        elif name in (schema.get('required') or []):
            type_ = kind.get('type')
            out[name] = kind['enum'][0] if 'enum' in kind else 'Makes the file' if type_ == 'string' else False if type_ == 'boolean' else 10000 if type_ in ('number', 'integer') else [] if type_ == 'array' else {}
    return out


def decide(words, after, tools, got=''):
    """`words` is what the person said last, `after` how many tools have answered since."""
    if 'use the browser' in words.lower() and after < 2:
        name = next((name for name, schema in tools if name.split('_')[-1] == 'browser'), None)
        page = next((word for word in words.split() if word.startswith('http')), 'about:blank')
        return 'I look at it.', (name, {'do': 'wait', 'text': 'Never there'} if after else {'do': 'open', 'url': page})
    if 'attached this file' in words or 'attached these files' in words:
        path = next(line[2:].rsplit(' (', 1)[0] for line in words.split('attached', 1)[1].split('\n') if line.startswith('- ') and '.txt' in line)
        name, schema = pick(tools)
        if after:
            return f'It says: {got}', None
        return 'I open it.', (name, fill(schema, f"cat '{path}'")) if name else None
    if after:
        return 'I have seen the page.' if 'use the browser' in words.lower() else 'The file hello.txt is there.', None
    if 'make the file' in words.lower():
        name, schema = pick(tools)
        if name:
            return 'I make it.', (name, fill(schema, 'echo hello from the practice model > hello.txt'))
        return 'There is no tool for that.', None
    return 'I am the practice model.', None


class Endpoint(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    #: Once somebody reached the limit, there is room again from then on.
    free = 0

    def log_message(self, *_):
        pass

    def send(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header('content-type', 'application/json')
        self.send_header('content-length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_HEAD(self):
        self.send_response(200); self.send_header('content-length', '0'); self.end_headers()

    def do_GET(self):
        self.send(200, {'object': 'list', 'data': [{'id': 'practice-large', 'object': 'model', 'type': 'model', 'display_name': 'Practice', 'context_length': 200000}]})

    def do_POST(self):
        ask = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))) or b'{}')
        key = self.headers.get('x-api-key') or self.headers.get('authorization', '').removeprefix('Bearer ')
        print(self.path, ask.get('model'), key == 'practice', [t.get('name') or t.get('function', {}).get('name') for t in ask.get('tools') or []][:40], flush=True)
        if key != 'practice':
            return self.send(401, {'type': 'error', 'error': {'type': 'authentication_error', 'message': 'Wrong key'}})
        path = self.path.split('?')[0]
        if path.endswith('/count_tokens'):
            return self.send(200, {'input_tokens': 1000})
        kind = 'anthropic' if path.endswith('/messages') else 'responses' if path.endswith('/responses') else 'chat' if path.endswith('/chat/completions') else None
        if not kind:
            return self.send(404, {'error': {'message': 'Not here'}})
        text = lambda content: content if isinstance(content, str) else ' '.join(part.get('text', '') for part in content or [] if isinstance(part, dict))
        words, after, got = '', 0, ''
        for item in ask.get('input' if kind == 'responses' else 'messages') if not isinstance(ask.get('input'), str) else [{'role': 'user', 'content': ask['input']}]:
            role, content = item.get('role'), item.get('content')
            if kind == 'anthropic' and role == 'user' and isinstance(content, list) and any(part.get('type') == 'tool_result' for part in content):
                after += 1
                got = ' '.join(text(part.get('content')) for part in content if part.get('type') == 'tool_result')
            elif role == 'user' and text(content).strip():
                words, after, got = text(content), 0, ''
            elif role == 'tool' or item.get('type') in ('function_call_output', 'custom_tool_call_output', 'local_shell_call_output'):
                after += 1
                got = str(item.get('output') or text(content))
        tools = []
        for tool in ask.get('tools') or []:
            for tool in tool.get('tools', [tool]):
                body = tool.get('function', tool)
                if body.get('name'):
                    tools.append((body['name'], body.get('input_schema') or body.get('parameters') or {}))
        if 'reach the limit' in words.lower():
            Endpoint.free = Endpoint.free or time.time() + 45
            if time.time() < Endpoint.free:
                at = time.strftime('%-I:%M%p', time.localtime(Endpoint.free + 10)).lower()
                return self.send(400, {'type': 'error', 'error': {'type': 'invalid_request_error', 'message': f"You've hit your session limit \u00b7 resets {at} (UTC)"}})
        say, call = decide(words, after, tools, got)
        out = getattr(self, f'in_{kind}')(say, call, ask)
        if not ask.get('stream'):
            return self.send(200, out['whole'])
        self.send_response(200)
        self.send_header('content-type', 'text/event-stream')
        self.send_header('connection', 'close')
        self.end_headers()
        self.close_connection = True
        for event in out['events']:
            head = f"event: {event['type']}\n" if kind != 'chat' else ''
            self.wfile.write(f'{head}data: {json.dumps(event)}\n\n'.encode())
            self.wfile.flush()
            time.sleep(0.01)
        if kind == 'chat':
            self.wfile.write(b'data: [DONE]\n\n')

    def in_chat(self, say, call, ask):
        base = {'id': 'x', 'object': 'chat.completion.chunk', 'created': 1, 'model': ask.get('model')}
        usage = {'prompt_tokens': 1000, 'completion_tokens': 20, 'total_tokens': 1020}
        calls = [{'index': 0, 'id': f'call_{time.time_ns()}', 'type': 'function', 'function': {'name': call[0], 'arguments': json.dumps(call[1])}}] if call else None
        end = 'tool_calls' if call else 'stop'
        events = [{**base, 'choices': [{'index': 0, 'delta': {'role': 'assistant', 'content': say}, 'finish_reason': None}]}]
        if calls:
            events.append({**base, 'choices': [{'index': 0, 'delta': {'tool_calls': calls}, 'finish_reason': None}]})
        events.append({**base, 'choices': [{'index': 0, 'delta': {}, 'finish_reason': end}], 'usage': usage})
        return {'events': events, 'whole': {**base, 'object': 'chat.completion', 'choices': [{'index': 0, 'message': {'role': 'assistant', 'content': say, **({'tool_calls': calls} if calls else {})}, 'finish_reason': end}], 'usage': usage}}

    def in_anthropic(self, say, call, ask):
        usage = {'input_tokens': 1000, 'output_tokens': 20, 'cache_creation_input_tokens': 0, 'cache_read_input_tokens': 0}
        blocks = [{'type': 'text', 'text': say}] + ([{'type': 'tool_use', 'id': f'toolu_{time.time_ns()}', 'name': call[0], 'input': call[1]}] if call else [])
        whole = {'id': f'msg_{time.time_ns()}', 'type': 'message', 'role': 'assistant', 'model': ask.get('model'), 'content': blocks, 'stop_reason': 'tool_use' if call else 'end_turn', 'stop_sequence': None, 'usage': usage}
        events = [{'type': 'message_start', 'message': {**whole, 'content': [], 'stop_reason': None}}]
        for i, block in enumerate(blocks):
            if block['type'] == 'text':
                events += [{'type': 'content_block_start', 'index': i, 'content_block': {'type': 'text', 'text': ''}}, {'type': 'content_block_delta', 'index': i, 'delta': {'type': 'text_delta', 'text': say}}]
            else:
                events += [{'type': 'content_block_start', 'index': i, 'content_block': {**block, 'input': {}}}, {'type': 'content_block_delta', 'index': i, 'delta': {'type': 'input_json_delta', 'partial_json': json.dumps(block['input'])}}]
            events.append({'type': 'content_block_stop', 'index': i})
        events += [{'type': 'message_delta', 'delta': {'stop_reason': whole['stop_reason'], 'stop_sequence': None}, 'usage': usage}, {'type': 'message_stop'}]
        return {'events': events, 'whole': whole}

    def in_responses(self, say, call, ask):
        n = time.time_ns()
        items = [{'type': 'message', 'id': f'msg_{n}', 'role': 'assistant', 'status': 'completed', 'content': [{'type': 'output_text', 'text': say, 'annotations': []}]}]
        if call:
            items.append({'type': 'function_call', 'id': f'fc_{n}', 'call_id': f'call_{n}', 'name': call[0], 'arguments': json.dumps(call[1]), 'status': 'completed'})
        whole = {'id': f'resp_{n}', 'object': 'response', 'created_at': 1, 'status': 'completed', 'model': ask.get('model'), 'output': items, 'usage': {'input_tokens': 1000, 'output_tokens': 20, 'total_tokens': 1020, 'input_tokens_details': {'cached_tokens': 0}, 'output_tokens_details': {'reasoning_tokens': 0}}}
        events = [{'type': 'response.created', 'response': {**whole, 'status': 'in_progress', 'output': []}}]
        for i, item in enumerate(items):
            events.append({'type': 'response.output_item.added', 'output_index': i, 'item': {**item, 'status': 'in_progress', **({'content': []} if item['type'] == 'message' else {'arguments': ''})}})
            if item['type'] == 'message':
                where = {'item_id': item['id'], 'output_index': i, 'content_index': 0}
                events += [{'type': 'response.content_part.added', **where, 'part': {'type': 'output_text', 'text': '', 'annotations': []}}, {'type': 'response.output_text.delta', **where, 'delta': say}, {'type': 'response.output_text.done', **where, 'text': say}, {'type': 'response.content_part.done', **where, 'part': item['content'][0]}]
            else:
                events += [{'type': 'response.function_call_arguments.delta', 'item_id': item['id'], 'output_index': i, 'delta': item['arguments']}, {'type': 'response.function_call_arguments.done', 'item_id': item['id'], 'output_index': i, 'arguments': item['arguments']}]
            events.append({'type': 'response.output_item.done', 'output_index': i, 'item': item})
        events.append({'type': 'response.completed', 'response': whole})
        return {'events': [{**event, 'sequence_number': i} for i, event in enumerate(events)], 'whole': whole}


if __name__ == '__main__':
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8398
    print(f'The practice model listens on http://127.0.0.1:{port} and its key is: practice', flush=True)
    ThreadingHTTPServer(('127.0.0.1', port), Endpoint).serve_forever()
