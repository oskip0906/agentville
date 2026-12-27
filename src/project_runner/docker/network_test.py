# Only synthetic files in the test's private working directory.
from pathlib import Path


def allowed():
    return isolated_network('interfaces', 'routes')


lo = Path('interfaces/lo')
tunnel = Path('interfaces/tunl0')
v4 = Path('routes/route')
v6 = Path('routes/ipv6_route')
header = 'Iface\tDestination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n'
route4 = 'lo 0000007F 00000000 0001 0 0 0 000000FF 0 0 0\n'
route6 = ('0' * 32 + ' 00 ') * 2 + '0' * 32 + ' ffffffff 00000001 00000000 00200200       lo\n'

v4.parent.mkdir()
v4.write_text(header)
v6.write_text(route6)
lo.parent.mkdir()
assert not allowed()
lo.mkdir()
(lo / 'flags').write_text('0x9\n')
assert allowed()
tunnel.mkdir()
flags = tunnel / 'flags'
state = tunnel / 'operstate'
state.write_text('down\n')
flags.write_text('0x80\n')
assert allowed()
for value in ['0x81', '0xc0', '0x10080', '', '0x80 extra', 'garbage']:
    flags.write_text(value)
    assert not allowed(), value
flags.write_text('0x80')
for value in ['up', 'unknown', '']:
    state.write_text(value)
    assert not allowed(), value
state.write_text('down')

v4.write_text(header + route4)
assert allowed()
for table, good in [(v4, header + route4), (v6, route6)]:
    for bad in [good.replace('lo ', 'tunl0 ').replace('lo\n', 'tunl0\n'),
                good.replace('000000', 'ZZZZZZ'), good + 'incomplete\n']:
        table.write_text(bad)
        assert not allowed(), bad
    table.unlink()
    try:
        allowed()
    except FileNotFoundError:
        pass
    else:
        raise AssertionError('Missing route table did not block the supervisor')
    table.write_text(good)
    assert allowed()
