"""Time and peak memory of both versions on the designs from make_bench.py.

    python3 bench.py PYTHON_REPO RUST_PROGRAM DESIGN_FOLDER [REPEATS]

Every number is from a fresh process: best time and highest memory of the repeats.  The
outputs of both versions are compared too.
"""
import hashlib
import os
import subprocess
import sys
import tempfile
import time

REPO, BIN, DIR = (os.path.abspath(a) for a in sys.argv[1:4])
REPEATS = int(sys.argv[4]) if len(sys.argv) > 4 else 3

if os.name == "nt":
    import ctypes
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
            (n, ctypes.c_size_t) for n in ("peak_ws", "ws", "a", "b", "c", "d", "pagefile", "peak_pagefile")]

    info = ctypes.WinDLL("psapi").GetProcessMemoryInfo
    info.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]

    def finish(p):
        p.wait()
        c = Counters(cb=ctypes.sizeof(Counters))
        info(int(p._handle), ctypes.byref(c), c.cb)
        return c.peak_ws / 1e6
else:
    def finish(p):
        _, status, use = os.wait4(p.pid, 0)
        p.returncode = os.waitstatus_to_exitcode(status)
        return use.ru_maxrss * 1024 / 1e6


def run(cmd, env):
    with tempfile.TemporaryFile() as out:
        t = time.perf_counter()
        p = subprocess.Popen(cmd, stdout=out, stderr=subprocess.DEVNULL, env=env)
        mb = finish(p)
        t = time.perf_counter() - t
        out.seek(0)
        text = out.read().replace(b"\r\n", b"\n")
    if p.returncode:
        sys.exit("failed (%d): %s" % (p.returncode, " ".join(cmd)))
    return t, mb, hashlib.sha1(text).hexdigest()


# open the window, wait until the design is drawn and fitted, close it
PY_GUI = """
import sys, tkinter
from rtlgraph.gui import App
root = tkinter.Tk()
app = App(root, sys.argv[1:], None, False)
def look():
    done = app.design is not None and not app.busy and app.path
    root.after(200 if done else 20, root.destroy if done else look)
look()
root.mainloop()
"""


def main():
    env = dict(os.environ, PYTHONPATH=REPO, PYTHONIOENCODING="utf-8")
    py = [sys.executable, "-m", "rtlgraph", "--headless"]
    designs = [("netlist", [DIR + "/netlist/netlist.v"], "blk_0"), ("rtl", ["-f", DIR + "/rtl/rtl.f"], "unit_0")]
    print("%-8s %-16s %-14s %9s %10s" % ("design", "action", "version", "seconds", "peak MB"))
    same = True
    for name, src, mod in designs:
        for action in (["--ports", mod], ["--tree"], ["--detail", mod]):
            res = []
            with tempfile.TemporaryDirectory() as cache:
                env["XDG_CACHE_HOME"] = cache
                kinds = [("python", py + ["--no-cache"], REPEATS), ("python, cached", py, REPEATS),
                         ("rust", [BIN, "--headless"], REPEATS + 2)]
                for label, cmd, n in kinds:
                    if "cached" in label:
                        run(cmd + src + action, env)        # fill the cache first
                    r = [run(cmd + src + action, env) for _ in range(n)]
                    res.append(r[0][2])
                    print("%-8s %-16s %-14s %9.2f %10.0f" % (
                        name, action[0], label, min(x[0] for x in r), max(x[1] for x in r)), flush=True)
            if len(set(res)) != 1:
                same = False
                print("  outputs differ!")
    print("outputs are the same" if same else "OUTPUTS DIFFER")
    gui = os.path.join(os.path.dirname(BIN), "rtlgraph-gui" + os.path.splitext(BIN)[1])
    if not os.path.isfile(gui):
        return
    for name, src, _ in designs:
        for label, cmd in (("python", [sys.executable, "-c", PY_GUI] + src), ("rust", [gui, "--script", "quit"] + src)):
            r = [run(cmd, env) for _ in range(REPEATS)]
            print("%-8s %-16s %-14s %9.2f %10.0f" % (
                name, "window", label, min(x[0] for x in r), max(x[1] for x in r)), flush=True)


main()
