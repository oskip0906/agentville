# Embedded in the supervisor and the opt-in container test. Missing kernel
# data raises before the readiness signal, just like a failed cgroup read.
import os, re


def isolated_network(interfaces, routes):
    names = os.listdir(interfaces)
    if 'lo' not in names:
        return False
    for name in names:
        with open(f'{interfaces}/{name}/flags', encoding='ascii') as f:
            raw = f.read().strip()
        if not re.fullmatch(r'0x[0-9a-fA-F]{1,8}', raw):
            return False
        flags = int(raw, 16)
        if name == 'lo':
            if not flags & 0x8:  # IFF_LOOPBACK
                return False
            continue
        # Docker Desktop can expose dormant kernel tunnels even with no
        # networks attached. Reject IFF_UP, IFF_RUNNING and IFF_LOWER_UP.
        with open(f'{interfaces}/{name}/operstate', encoding='ascii') as f:
            if flags & (0x1 | 0x40 | 0x10000) or f.read().strip() != 'down':
                return False

    # Docker's isolated namespace can have local and reject routes on lo.
    # Validate the kernel row formats, including otherwise unused columns.
    with open(f'{routes}/route', encoding='ascii') as v4:
        if v4.readline().split() != 'Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT'.split():
            return False
        for line in v4:
            row = line.split()
            if len(row) != 11 or row[0] != 'lo':
                return False
            if not all(re.fullmatch(r'[0-9a-fA-F]{8}', row[i]) for i in (1, 2, 7)):
                return False
            if not re.fullmatch(r'[0-9a-fA-F]{4,8}', row[3]):
                return False
            if not all(row[i].isdecimal() for i in (4, 5, 6, 8, 9, 10)):
                return False
    with open(f'{routes}/ipv6_route', encoding='ascii') as v6:
        for line in v6:
            row = line.split()
            if len(row) != 10 or row[-1] != 'lo':
                return False
            for field, width in zip(row, (32, 2, 32, 2, 32, 8, 8, 8, 8)):
                if len(field) != width or not re.fullmatch(r'[0-9a-fA-F]+', field):
                    return False
            if int(row[1], 16) > 128 or int(row[3], 16) > 128:
                return False
    return True
