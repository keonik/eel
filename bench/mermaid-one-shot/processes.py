import ctypes

libproc = ctypes.CDLL('/usr/lib/libproc.dylib')
RUSAGE_INFO_V2 = 2
PROC_PIDTBSDINFO = 3
RESIDENT, FOOTPRINT = 6, 7


class BsdInfo(ctypes.Structure):
    _fields_ = [('head', ctypes.c_uint32 * 12), ('names', ctypes.c_char * 48), ('tail', ctypes.c_uint32 * 10)]


class Usage(ctypes.Structure):
    _fields_ = [('uuid', ctypes.c_uint8 * 16), ('fields', ctypes.c_uint64 * 18)]


def all_pids():
    buffer = (ctypes.c_int * 8192)()
    count = libproc.proc_listallpids(buffer, ctypes.sizeof(buffer))
    return [pid for pid in buffer[:count] if pid > 0]


def parent_and_group(pid):
    info = BsdInfo()
    if libproc.proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, ctypes.byref(info), ctypes.sizeof(info)) != ctypes.sizeof(info):
        return None
    return info.head[4], info.tail[1]


def executable(pid):
    path = ctypes.create_string_buffer(4096)
    return path.value.decode() if libproc.proc_pidpath(pid, path, len(path)) > 0 else ''


def memory(pid):
    usage = Usage()
    if libproc.proc_pid_rusage(pid, RUSAGE_INFO_V2, ctypes.byref(usage)) != 0:
        return None
    return usage.fields[RESIDENT], usage.fields[FOOTPRINT]


def family(root, private_directory, known):
    facts = {pid: parent_and_group(pid) for pid in all_pids()}
    known.add(root)
    for pid, fact in facts.items():
        if fact and (fact[1] == root or executable(pid).startswith(private_directory)):
            known.add(pid)
    grew = True
    while grew:
        grew = False
        for pid, fact in facts.items():
            if fact and fact[0] in known and pid not in known:
                known.add(pid)
                grew = True
    return [pid for pid in known if pid in facts]
