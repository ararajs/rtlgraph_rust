"""Print what `rtlgraph --dump-all --warnings` prints, from the Python version.

    python3 pydump.py PYTHON_REPO [source arguments, --force/--undef] > out.txt
"""
import io
import sys

if __name__ == "__main__":
    sys.path.insert(0, sys.argv[1])
from rtlgraph import cli  # noqa: E402
from rtlgraph.filelist import parse_args  # noqa: E402
from rtlgraph.generate import GENERATORS, Generator  # noqa: E402
from rtlgraph.project import Design  # noqa: E402
from rtlgraph.view import short_path  # noqa: E402


def dump(d, out):
    for f, line, msg in d.warnings:
        where = ("%s:%d: " % (short_path(f), line) if line else "%s: " % short_path(f)) if f else ""
        out.write("  %s%s\n" % (where, msg))
    tops = d.tops()
    for u in tops:
        why = d.top_reasons.get(u.name)
        out.write(u.name + ("   [not under any top module: %s]" % why if why else "") + "\n")
        cli._print_tree(d, u.name, out=out)
    for n in sorted(set(d.units) | set(d.packages)):
        cli._print_ports(d, n, out)
        if n not in d.units:
            continue
        cli._print_detail(d, n, out)
        g = Generator(d, d.units[n])
        for k, _ in GENERATORS:
            out.write("=== %s\n%s\n" % (g.filename(k), g.generate(k)))
    total = 0
    for n in sorted(d.units):
        u = d.units[n]
        for (line, typ, inst, reason, text) in d.check_instances(u):
            total += 1
            out.write("%s:%d: %s %s (in %s) looks like an instance but isn't shown: %s\n    %s\n" % (
                short_path(u.file), line, typ, inst, n, reason, text))
    out.write("%d possible missed instance(s) in %d module(s) checked\n" % (total, len(d.units)))
    for r in d.defines_table():
        out.write("%-28s %-10s %-6s tested:%-3d %s\n" % (
            r["name"], r["state"], "guard" if r["guard"] else "", len(r["tested"]),
            r["value"].replace("\n", " ")[:60]))


def main():
    out = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8", newline="\n")
    forced, rest, a = {}, [], sys.argv[2:]
    while a:
        x = a.pop(0)
        if x == "--force":
            k, _, v = a.pop(0).partition("=")
            forced[k] = v
        elif x == "--undef":
            forced[a.pop(0)] = None
        else:
            rest.append(x)
    d = Design(parse_args(rest), None)
    d.forced = forced
    d.build()
    dump(d, out)
    out.flush()


if __name__ == "__main__":
    main()
