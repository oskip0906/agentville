# Fixed PID 1. No project code runs until the importer succeeds and Rust
# releases this gate. The alarm also stops the container if the app dies.
import json, os, shutil, signal, subprocess, sys

signal.signal(signal.SIGALRM, lambda *_: os._exit(124))
signal.alarm(120)
def limit(name):
    with open('/sys/fs/cgroup/' + name, 'r') as f:
        return f.read().strip()

quota, period = map(int, limit('cpu.max').split())
with open('/proc/self/status', 'r') as f:
    status = dict(line.split(':', 1) for line in f if ':' in line)
if (int(status['NoNewPrivs']) != 1 or int(status['Seccomp']) != 2
        or int(status['CapEff'], 16) != 0
        or os.getuid() != 65534 or os.access('/work', os.W_OK)
        or int(limit('memory.max')) > 1073741824 or int(limit('memory.swap.max')) != 0
        or int(limit('pids.max')) > 128 or quota > 2 * period):
    sys.exit(125)
try:
    isolated = isolated_network('/sys/class/net', '/proc/net')
except (OSError, UnicodeError):
    isolated = False
if not isolated:
    os.write(1, b'N')
    os._exit(125)
os.write(1, b'R')
args = json.loads(sys.stdin.buffer.readline(65536))
if isinstance(args, dict):
    # Save-time probe. Never execute a check or receive project contents.
    for i, name in enumerate(args['tools'], 1):
        if ('/' not in name or name.startswith(('/bin/', '/usr/', '/opt/'))) and shutil.which(name) is None:
            os.write(1, bytes([i]))
            os._exit(125)
    os.write(1, b'D')
    os._exit(0)

os.chdir('/work')
os.mkdir('/tmp/home')
env = dict(PATH=os.environ['PATH'], HOME='/tmp/home', TMPDIR='/tmp', LANG='C.UTF-8',
           CARGO_NET_OFFLINE='true', CARGO_BUILD_JOBS='2', CARGO_TARGET_DIR='/tmp/target',
           npm_config_offline='true', npm_config_cache='/tmp/npm', PIP_NO_INDEX='1',
           PYTEST_ADDOPTS='-o cache_dir=/tmp/pytest-cache', PYTHONDONTWRITEBYTECODE='1',
           GOCACHE='/tmp/go', GOPROXY='off')
# A dependency-free crate may need to generate its first lockfile in scratch.
if os.path.basename(args[0]) == 'cargo' and os.path.isfile('Cargo.toml') and not os.path.exists('Cargo.lock'):
    os.mkdir('/tmp/package')
    for name in os.listdir('.'):
        os.symlink('/work/' + name, '/tmp/package/' + name)
    os.chdir('/tmp/package')
try:
    code = subprocess.run(args, env=env, stdin=subprocess.DEVNULL, stderr=1).returncode
except OSError:
    os.write(1, b'M')
    os._exit(125)
os.write(1, b'D')
os._exit(code if code >= 0 else 128 - code)
