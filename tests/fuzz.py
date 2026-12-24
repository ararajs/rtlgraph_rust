"""Compare both versions on randomly damaged sources.

    python3 fuzz.py PYTHON_REPO RUST_PROGRAM [SECONDS] [FIRST_SEED]

Each case takes a few real files, deletes, repeats, swaps or inserts pieces, and expects
the same report from both.  Cases the Python parser itself gives up on are not counted.
"""
import contextlib
import difflib
import glob
import io
import os
import random
import re
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO, BIN = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
SECS = float(sys.argv[3]) if len(sys.argv) > 3 else 20
SEED = int(sys.argv[4]) if len(sys.argv) > 4 else 0
sys.path[:0] = [REPO, HERE]
from pydump import dump  # noqa: E402
from same import same  # noqa: E402
from rtlgraph.filelist import parse_args  # noqa: E402
from rtlgraph.project import Design  # noqa: E402

TOK = re.compile(r"\s+|`?\w+|//[^\n]*|/\*.*?\*/|\"[^\"\n]*\"|.", re.S)
EXTRA = ("begin end ( ) [ ] { } ; , : . = <= # @ ` `` ' '{ :: * ? `ifdef `ifndef `else `elsif `endif `define "
         "`undef `include module endmodule interface package endpackage case endcase generate assign "
         "always_ff if else for typedef struct packed enum input output wire logic parameter 8'hff "
         "\"s\" \\esc[1] 1'b0 $clog2 (* *) // /* */ function endfunction property bind .* -> && || !").split()


def sources():
    out = [open(p, encoding="utf-8").read() for p in
           glob.glob(REPO + "/examples/rtl/**/*.*v*", recursive=True) + glob.glob(REPO + "/tests/data/*")
           + glob.glob(HERE + "/data/packages/*")]
    text = open(REPO + "/tests/test_rtlgraph.py", encoding="utf-8").read()
    for m in re.finditer(r'"((?:[^"\\\n]|\\.)*)"(?:\s*\n\s*"((?:[^"\\\n]|\\.)*)")*', text):
        parts = re.findall(r'"((?:[^"\\\n]|\\.)*)"', m.group(0))
        s = "".join(parts).replace("\\n", "\n").replace('\\"', '"').replace("\\\\", "\\")
        if "module" in s or "`" in s:
            out.append(s)
    return out


def damage(r, text):
    t = TOK.findall(text)
    if not t:
        return text
    for _ in range(r.choice((0, 1, 1, 2, 3, 6))):
        i = r.randrange(len(t) + 1)
        n = r.choice((1, 1, 1, 2, 5, 20))
        k = r.randrange(5)
        if k == 0:
            del t[i:i + n]
        elif k == 1:
            t[i:i] = t[i:i + n]
        elif k == 2:
            t[i:i] = [" ", r.choice(EXTRA), r.choice((" ", "\n"))]
        elif k == 3:
            j = r.randrange(len(t) + 1)
            t[i:i] = t[j:j + n]
        else:
            t = t[:i] if r.random() < .1 else t
    return "".join(t)


def main():
    os.environ["RTLGRAPH_WHOLE_FILES"] = "1"    # brackets may be unbalanced here
    pool = sources()
    end = time.time() + SECS
    seed, done, bad, gave_up = SEED, 0, 0, 0
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        while time.time() < end:
            r = random.Random(seed)
            names = []
            for old in os.listdir("."):
                os.remove(old)
            for k in range(r.choice((1, 1, 2, 3))):
                names.append("f%d.%s" % (k, r.choice(("sv", "sv", "v", "svh"))))
                with open(names[-1], "w", encoding="utf-8", newline="\n") as f:
                    f.write(damage(r, r.choice(pool)))
            args = r.choice((["."], names))
            opts = r.choice(([], [], ["--force=SYNTHESIS=1"], ["--undef", "HAS_DEBUG"]))
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                d = Design(parse_args(args), None)
                if opts:
                    d.forced = {"HAS_DEBUG": None} if len(opts) == 2 else {"SYNTHESIS": "1"}
                try:
                    d.build()
                    buf = io.StringIO()
                    dump(d, buf)
                    want = buf.getvalue()
                except Exception:
                    want = "parser error"
            if "parser error" in want:
                gave_up += 1
                seed += 1
                continue
            p = subprocess.run([BIN, "--headless", "--dump-all", "--warnings"] + opts + args,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
            got = p.stderr.decode("utf-8").split("\n", 1)[-1] + p.stdout.decode("utf-8")
            done += 1
            if not same(got, want):
                bad += 1
                if bad <= int(os.environ.get("SHOW", "4")):
                    print("--- seed", seed, args, opts)
                    for l in list(difflib.unified_diff(want.splitlines(), got.splitlines(), "python", "rust",
                                                       n=0, lineterm=""))[2:10]:
                        print("   ", l[:200])
            seed += 1
        os.chdir(HERE)
    print("seeds %d-%d: %d compared, %d differ, %d the Python version gave up on" % (
        SEED, seed - 1, done, bad, gave_up))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
