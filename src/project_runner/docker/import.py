# Fixed importer, run by the image's isolated Python as a different, unprivileged
# user from the checks. The host has validated every path and bounded all sizes.
import json, os, sys

source = sys.stdin.buffer
os.chdir('/work')
if os.getuid() != 65533 or not os.access('.', os.W_OK):
    sys.exit(1)
os.umask(0o022)
while True:
    header = json.loads(source.readline(8192))
    if header == []:
        break
    path, remaining, executable = header
    if any(p in ('', '.', '..', '.git') for p in path.split('/')):
        sys.exit(1)
    os.makedirs(os.path.dirname(path) or '.', exist_ok=True)
    with open(path, 'xb') as dest:
        while remaining:
            data = source.read(min(remaining, 65536))
            if not data:
                sys.exit(1)
            dest.write(data)
            remaining -= len(data)
    os.chmod(path, 0o555 if executable else 0o444)
if source.read(1):
    sys.exit(1)
os.write(1, b'OK')
