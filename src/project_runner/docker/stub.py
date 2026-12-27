#!/usr/bin/python3 -I
"""Offline CLI double. No command, project code or container script is run."""
import json, os, sys, time
from pathlib import Path

args = sys.argv[1:]
assert args[:4] == ['--config', os.getcwd(), '--host', 'unix:///var/run/docker.sock']
assert os.environ['HOME'] == os.environ['USERPROFILE'] == os.getcwd()
assert not {'DOCKER_HOST', 'DOCKER_CONTEXT', 'DOCKER_CONFIG', 'CODEX_HOME'} & set(os.environ)
op, *flags = args[4:]
mode = Path('mode').read_text() if Path('mode').exists() else ''
image = 'sha256:' + 'a' * 64
cid = 'b' * 64
if op == 'version':
    print('linux')
elif op == 'image':
    assert flags[:2] == ['inspect', '--format']
    template, name = flags[2:]
    config = {'Volumes': {'/data': {}}} if name == 'test:volume' else {}
    # Docker 29 evaluates the raw inspect map with missingkey=error.
    if '.Config.Volumes' in template and 'Volumes' not in config:
        sys.exit('map has no entry for key "Volumes"')
    assert '{{if index .Config "Volumes"}}volumes{{else}}plain{{end}}' in template
    print(image, 'linux', 'volumes' if config.get('Volumes') else 'plain')
elif op == 'create':
    assert {'--pull=never', '--read-only', '--network=none', '--user=65534:65534',
            '--cap-drop=ALL', '--security-opt=no-new-privileges', '--no-healthcheck',
            '--log-driver=none', '--cpus=2', '--memory=1g', '--memory-swap=1g',
            '--pids-limit=128', image} <= set(flags)
    assert not {'--privileged', '-v', '--volume', '--mount', '-e', '--env-file'} & set(flags)
    Path('name').write_text(flags[1])
    if mode == 'create-error':
        sys.exit(1)
    Path('network-inspected').unlink(missing_ok=True)
    Path('started').unlink(missing_ok=True)
    print(cid)
elif op == 'exec':
    assert flags[:3] == ['-i', '--user=65533:65533', cid]
    data = sys.stdin.buffer.read()
    assert b'uncommitted sentinel' not in data
    Path('snapshot').write_bytes(data)
    if mode != 'no-ack':
        os.write(1, b'OK')
elif op == 'start':
    Path('started').touch()
    assert flags == ['-ai', cid] and Path('network-inspected').exists()
    if mode == 'network-rejected':
        os.write(1, b'N')
        sys.exit(125)
    os.write(1, b'R')
    request = json.loads(sys.stdin.readline())
    code, text, marker = 0, b'', b'D'
    if isinstance(request, dict):
        assert Path('snapshot').read_bytes() == b'[]\n'
        if 'absent' in request['tools']:
            code, marker = 125, b'\x02'
    elif mode == 'hang':
        time.sleep(30)
    elif mode == 'fail':
        code, text = 7, b'diagnostic'
    elif mode == 'flood':
        text = b'x' * 300000
    elif mode == 'disconnect':
        marker = b''
    elif mode == '':
        data = Path('snapshot').read_bytes()
        assert request == ['python3', '-m', 'unittest', 'discover']
        assert data.endswith(b'[]\n')
        if b'x * 2' in data:
            text = b'Ran 1 test'
        else:
            code, text = 1, b'AssertionError'
    Path('exit').write_text(str(code))
    sys.stdout.buffer.write(text + marker)
    sys.exit(code)
elif op == 'container':
    assert flags[:2] == ['inspect', '--format'] and flags[-1] == cid
    if flags[2] == '{{.HostConfig.NetworkMode}}':
        Path('network-inspected').touch()
        if mode == 'inspect-error':
            sys.exit(1)
        print({'bridge': 'bridge', 'bad-mode': 'none extra', 'missing-mode': ''}.get(mode, 'none'))
        sys.exit(0)
    assert flags[2] == '{{json .State}}'
    print(json.dumps(dict(Status='exited', OOMKilled=mode=='oom', Error='',
                          ExitCode=9 if mode=='wrong-exit' else int(Path('exit').read_text()))))
elif op == 'rm':
    assert flags == ['--force', '--volumes', Path('name').read_text()]
    Path('removed').touch()
    print(flags[-1])
    sys.exit(mode == 'cleanup')
else:
    sys.exit(2)
