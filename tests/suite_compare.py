"""Run the Python version's own test suite and, for every design it builds, check that
the Rust program reports exactly the same thing.

    python3 suite_compare.py PYTHON_REPO RUST_PROGRAM
"""
import difflib
import io
import os
import subprocess
import sys
import unittest

REPO, BIN = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
sys.path[:0] = [REPO, os.path.join(REPO, "tests")]
import test_rtlgraph as suite  # noqa: E402
from rtlgraph import cli, filelist, project  # noqa: E402
from pydump import dump  # noqa: E402
from same import same  # noqa: E402

count, bad = 0, []
real_parse, real_build = filelist.parse_args, project.Design.build


def with_base(a, base):
    """The Rust program has no `base`; give it full paths instead."""
    if base is None or a.startswith("-") or "=" in a:
        return a
    if a.startswith("+"):
        return "+incdir+" + os.path.join(base, a[8:]) if a.startswith("+incdir+") else a
    p = os.path.join(base, a)
    return p if os.path.exists(p) or "*" in p else a


def parse_args(args, base=None, src=None, depth=0):
    r = real_parse(args, base, src, depth)
    if depth == 0:
        r.test_args = None if src is not None else [with_base(str(a), base) for a in args]
    return r


def build(self, *a, **k):
    global count
    r = real_build(self, *a, **k)
    args = getattr(self.src, "test_args", None)
    if args is None:
        return r
    buf = io.StringIO()
    dump(self, buf)
    cmd = [BIN, "--headless", "--dump-all", "--warnings"]
    for n, v in self.forced.items():
        cmd += ["--undef", n] if v is None else ["--force=%s=%s" % (n, v)]
    p = subprocess.run(cmd + args, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    err = p.stderr.decode("utf-8").replace("\r\n", "\n").split("\n", 1)[1]
    got = err + p.stdout.decode("utf-8")
    count += 1
    if not same(got, buf.getvalue()):
        bad.append((unittest_name(), args, buf.getvalue(), got))
    return r


def unittest_name():
    f = sys._getframe()
    while f:
        s = f.f_locals.get("self")
        if isinstance(s, unittest.TestCase):
            return s.id()
        f = f.f_back
    return "?"


for m in (filelist, cli, suite):
    if hasattr(m, "parse_args"):
        m.parse_args = parse_args
project.Design.build = build
res = unittest.TextTestRunner(stream=io.StringIO()).run(unittest.defaultTestLoader.loadTestsFromModule(suite))
for t, text in res.failures + res.errors:
    print(t, text[-600:])
print("%d tests (%d failed), %d designs compared, %d differ" % (
    res.testsRun, len(res.failures) + len(res.errors), count, len(bad)))
for name, args, want, got in bad[:int(os.environ.get("SHOW", "5"))]:
    print("---", name, args)
    for l in list(difflib.unified_diff(want.splitlines(), got.splitlines(), "python", "rust", n=0, lineterm=""))[:14]:
        print("   ", l)
sys.exit(1 if bad else 0)
