"""Compare two reports: text and integers must match exactly, real numbers to a relative
1e-9 (their last digits can depend on the machine).

    python3 same.py FILE FILE        exit code 0 if they are the same
"""
import math
import re
import sys

REAL = re.compile(r"(?<![\w.])\d+(?:\.\d+(?:[eE][+-]?\d+)?|[eE][+-]?\d+)(?![\w.])")


def same_line(a, b):
    if a == b:
        return True
    return REAL.sub("#", a) == REAL.sub("#", b) and all(
        math.isclose(float(x), float(y), rel_tol=1e-9) for x, y in zip(REAL.findall(a), REAL.findall(b)))


def same(a, b):
    if a == b:
        return True
    a, b = a.split("\n"), b.split("\n")
    return len(a) == len(b) and all(map(same_line, a, b))


assert same("w -> 0.30000000000000004 x", "w -> 0.3 x") and same("2e-09", "2.0000000000001e-09")
assert not same("2e-09", "0.0") and not same("[8 bits]", "[7 bits]") and not same("a[1.5]", "b[1.5]")

if __name__ == "__main__":
    texts = [open(p, encoding="utf-8", errors="replace").read() for p in sys.argv[1:3]]
    sys.exit(0 if same(*texts) else 1)
