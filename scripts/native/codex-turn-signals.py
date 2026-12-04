"""Verify native App Server signals using only a disposable profile and loopback provider."""

import http.server, json, os, pathlib, queue, subprocess, sys, tempfile, threading, time

class Provider(http.server.BaseHTTPRequestHandler):

    def log_message(self, *_):
        pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers['Content-Length']))
        if b'SYNTHETIC_INTERRUPT' in data:
            gate.wait(15)
        if b'SYNTHETIC_FAIL' in data:
            body = b'{"error":{"message":"synthetic fixture error","type":"invalid_request_error"}}'
            self.send_response(400)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        i = {'type': 'message', 'id': 'msg_fixture', 'role': 'assistant', 'status': 'completed', 'content': [{'type': 'output_text', 'text': 'synthetic answer', 'annotations': []}]}
        r = {'id': 'resp_fixture', 'object': 'response', 'created_at': 1, 'status': 'completed', 'model': 'synthetic', 'output': [i], 'parallel_tool_calls': True, 'usage': {'input_tokens': 2, 'output_tokens': 2, 'total_tokens': 4, 'input_tokens_details': {'cached_tokens': 0}, 'output_tokens_details': {'reasoning_tokens': 0}}}
        seq = [('response.created', {'response': {**r, 'status': 'in_progress', 'output': []}}), ('response.output_item.added', {'output_index': 0, 'item': {**i, 'status': 'in_progress'}}), ('response.output_item.done', {'output_index': 0, 'item': i}), ('response.completed', {'response': r})]
        body = ''.join((f'event: {tag}\ndata: ' + json.dumps({'type': tag, 'sequence_number': n, **payload}) + '\n\n' for n, (tag, payload) in enumerate(seq))).encode()
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass
gate = threading.Event()

class Client:

    def __init__(self, exe, project, env):
        self.p = subprocess.Popen([exe, 'app-server', '--stdio'], cwd=project, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.q = queue.Queue()
        self.pending = []
        self.next = 1

        def receive():
            for line in self.p.stdout:
                self.q.put(json.loads(line))
        threading.Thread(target=receive, daemon=True).start()
        self.rpc('initialize', {'clientInfo': {'name': 'sleek-fixture', 'version': '0.1.0'}, 'capabilities': {'experimentalApi': True}})
        self.write({'method': 'initialized', 'params': {}})

    def write(self, v):
        self.p.stdin.write(json.dumps(v) + '\n')
        self.p.stdin.flush()

    def pick(self, predicate):
        for n, x in enumerate(self.pending):
            if predicate(x):
                return self.pending.pop(n)
        limit = time.monotonic() + 16
        while time.monotonic() < limit:
            try:
                x = self.q.get(timeout=max(0, limit - time.monotonic()))
            except queue.Empty:
                break
            if predicate(x):
                return x
            self.pending.append(x)
        raise RuntimeError('Expected notification not observed; buffered methods: ' + str([x.get('method') for x in self.pending]))

    def rpc(self, method, params):
        n = self.next
        self.next += 1
        self.write({'id': n, 'method': method, 'params': params})
        r = self.pick(lambda x: x.get('id') == n)
        if 'error' in r:
            raise RuntimeError(method + ' failed: ' + str(r['error'].get('message', ''))[:400])
        return r['result']

    def trust(self, project, hook_cmd):

        def hooks():
            return [h for row in self.rpc('hooks/list', {'cwds': [str(project)]})['data'] for h in row['hooks']]
        entries = hooks()
        assert len(entries) == 1
        h = entries[0]
        assert h['source'] == 'project' and h['command'] == hook_cmd and (not h['isManaged'])
        assert h['trustStatus'] == 'untrusted' and h['currentHash'].startswith('sha256:')
        self.rpc('config/batchWrite', {'edits': [{'keyPath': 'hooks.state', 'value': {h['key']: {'enabled': True, 'trusted_hash': h['currentHash']}}, 'mergeStrategy': 'upsert'}], 'reloadUserConfig': True})
        after = hooks()[0]
        assert after['trustStatus'] == 'trusted' and after['currentHash'] == h['currentHash']

    def turn(self, tid, expected='completed'):
        marker = {'completed': 'SYNTHETIC_COMPLETE', 'interrupted': 'SYNTHETIC_INTERRUPT', 'failed': 'SYNTHETIC_FAIL'}[expected]
        result = self.rpc('turn/start', {'threadId': tid, 'input': [{'type': 'text', 'text': marker, 'text_elements': []}]})
        turn_id = result['turn']['id']

        def wait_for(method):
            v = self.pick(lambda x: x.get('method') == method and x.get('params', {}).get('threadId') == tid and (x['params'].get('turn', {}).get('id') == turn_id))
            return v['params']['turn']
        assert wait_for('turn/started')['status'] == 'inProgress'
        if expected == 'interrupted':
            self.rpc('turn/interrupt', {'threadId': tid, 'turnId': turn_id})
        turn = wait_for('turn/completed')
        assert turn['status'] == expected
        duration = turn.get('durationMs')
        print(f"turn/started → turn/completed: {turn['status']}; paired by exact thread and turn; duration reported={isinstance(duration, int)}", flush=True)
        return turn_id

    def close(self):
        self.p.terminate()
        try:
            self.p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.p.kill()
            self.p.wait(timeout=5)

def main(exe):
    with tempfile.TemporaryDirectory(prefix='sleek-codex-signal-') as d:
        root = pathlib.Path(d).resolve()
        project = root / 'project'
        project.mkdir()
        profile = root / 'profile'
        profile.mkdir()
        server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_address[1]
        (profile / 'config.toml').write_text(f'check_for_update_on_startup = false\nmodel = "synthetic"\nmodel_provider = "fixture"\napproval_policy = "never"\nsandbox_mode = "workspace-write"\n[model_providers.fixture]\nname = "Local fixture"\nbase_url = "http://127.0.0.1:{port}/v1"\nwire_api = "responses"\nenv_key = "SLEEK_FIXTURE_KEY"\n[projects."{project}"]\ntrust_level = "trusted"\n[analytics]\nenabled = false\n[features]\nplugins = false\nremote_plugin = false\nin_app_updates = false\n')
        env = {k: v for k, v in os.environ.items() if k in ('PATH', 'LANG', 'USER', 'TMPDIR')}
        env.update(HOME=str(root), CODEX_HOME=str(profile), SLEEK_FIXTURE_KEY='local-fixture')
        print(subprocess.check_output([exe, '--version'], env=env, text=True).strip(), flush=True)
        c = Client(exe, project, env)
        try:
            t = c.rpc('thread/start', {'cwd': str(project)})['thread']
            first = c.turn(t['id'])
        finally:
            c.close()
        c = Client(exe, project, env)
        try:
            resumed = c.rpc('thread/resume', {'threadId': t['id'], 'excludeTurns': True})['thread']
            assert resumed['id'] == t['id']
            print('resume across process restart: retains thread identity', flush=True)
            fork = c.rpc('thread/fork', {'threadId': t['id'], 'excludeTurns': True})['thread']
            assert fork['id'] != t['id']
            session_field = t.get('sessionId') is not None and fork.get('sessionId') is not None
            print('fork: distinct thread identity; session group exposed=' + str(session_field) + ('; same group=' + str(fork['sessionId'] == t['sessionId']) if session_field else ''), flush=True)
            assert c.turn(fork['id']) != first
            assert c.turn(t['id'], expected='interrupted') != first
            assert c.turn(t['id'], expected='failed') != first
        finally:
            c.close()
            gate.set()
        import shlex
        hook = root / 'fixture-stop.py'
        events = root / 'stop-flags.jsonl'
        hook.write_text("import json, pathlib, sys\nevent=json.load(sys.stdin)\nactive=event.get('stop_hook_active')\nassert isinstance(active,bool)\nwith pathlib.Path(sys.argv[1]).open('a') as out: out.write(json.dumps(active)+'\\n')\nprint(json.dumps({} if active else {'decision':'block','reason':'One synthetic continuation step.'}))\n")
        command = shlex.join([sys.executable, str(hook), str(events)])
        (project / '.codex').mkdir()
        (project / '.codex' / 'hooks.json').write_text(json.dumps({'hooks': {'Stop': [{'hooks': [{'type': 'command', 'command': command}]}]}}))
        c = Client(exe, project, env)
        try:
            c.trust(project, command)
            tid = c.rpc('thread/start', {'cwd': str(project)})['thread']['id']
            turn = c.turn(tid)
            c.rpc('thread/read', {'threadId': tid, 'includeTurns': True})
            assert not any((x.get('method') == 'turn/completed' and x.get('params', {}).get('turn', {}).get('id') == turn for x in c.pending))
            assert events.read_text().splitlines() == ['false', 'true']
            print('Stop hook: observed false then true; one terminal App Server result, so first Stop is not terminal.', flush=True)
        finally:
            c.close()
            server.shutdown()
            server.server_close()
        print('PASS: native Codex protocol; isolated local provider; no identifiers or payloads retained by probe.')
if __name__ == '__main__':
    main(sys.argv[1])
