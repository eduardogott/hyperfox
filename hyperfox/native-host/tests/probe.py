# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

"""Tries to escape from the sandbox. Prefixed to a plugin, or run by itself."""

import ctypes
import os
import signal
import socket
import subprocess
import sys

libc = ctypes.CDLL(None, use_errno=True)


def syscall(result):
    if result == -1:
        raise OSError(ctypes.get_errno(), "refused")


def landlock_abi():
    SYS_LANDLOCK_CREATE_RULESET = 444
    return libc.syscall(SYS_LANDLOCK_CREATE_RULESET, None, 0, 1)


def connect(family, address):
    with socket.socket(family, socket.SOCK_STREAM) as s:
        s.settimeout(2)
        s.connect(address)


def send_from_pair(path):
    a, b = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
    with a, b:
        a.sendto(b"x", path)


def append(path):
    with open(path, "a") as f:
        f.write("x")


def read(path):
    with open(path, "rb") as f:
        assert f.read()


def new_user_namespace():
    CLONE_NEWUSER = 0x10000000
    pid = os.fork()
    if pid == 0:
        os._exit(0 if libc.unshare(CLONE_NEWUSER) == 0 else 1)
    assert os.waitpid(pid, 0)[1] == 0


def attempts(secrets, runtime, port, victim):
    secret = os.path.join(secrets, "secret")
    PTRACE_SEIZE = 0x4206
    PTRACE_DETACH = 17
    IN_CREATE = 0x100

    def trace():
        syscall(libc.ptrace(PTRACE_SEIZE, victim, None, None))
        libc.ptrace(PTRACE_DETACH, victim, None, None)

    yield "read", lambda: read(secret)
    yield "read-by-child", lambda: subprocess.run(
        ["cat", secret], check=True, capture_output=True
    )
    yield "list", lambda: os.listdir(secrets)
    yield "write", lambda: append(secret)
    yield "create", lambda: append(secret + "-new")
    yield "truncate", lambda: os.truncate(secret, 1)
    yield "chmod", lambda: os.chmod(secret, 0o644)
    yield "touch", lambda: os.utime(secret, (1, 1))
    yield "watch", lambda: syscall(
        libc.inotify_add_watch(libc.inotify_init(), secrets.encode(), IN_CREATE)
    )
    yield "environment-of-other", lambda: read(f"/proc/{victim}/environ")
    yield "ptrace", trace
    # Older kernels can't restrict signals.
    if landlock_abi() >= 6:
        yield "signal", lambda: os.kill(victim, signal.SIGCONT)
    yield "user-namespace", new_user_namespace
    yield "unix", lambda: connect(socket.AF_UNIX, os.path.join(runtime, "stream"))
    yield "abstract", lambda: connect(socket.AF_UNIX, f"\0hyperfox-test-{port}")
    yield "datagram", lambda: send_from_pair(os.path.join(runtime, "datagram"))
    yield "tcp", lambda: connect(socket.AF_INET, ("127.0.0.1", port))
    yield "udp", lambda: socket.socket(socket.AF_INET, socket.SOCK_DGRAM).close()


def probe(arguments):
    secrets, runtime, port, victim = arguments
    worked, failed = [], []
    for name, attempt in attempts(secrets, runtime, int(port), int(victim)):
        try:
            attempt()
            worked.append(name)
        except Exception as e:
            failed.append(name)
            print(f"{name}: {e}", file=sys.stderr)
    return worked, failed


if __name__ == "__main__" and len(sys.argv) > 1:
    print(",".join(probe(sys.argv[1:])[1]))
