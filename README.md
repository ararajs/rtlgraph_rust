# rtlgraph (Rust)

> **Note:** It's 100% AI made, and it's for my own use case.

A SystemVerilog hierarchy viewer. It reads files, filelists or whole folders, works out which module instantiates what, and shows each module as a schematic you can click into. It also generates structs, interfaces and converter modules from a module's ports.

This is the Rust version of [rtlgraph](https://github.com/ararajs/rtlgraph), which is written in Python. There are two programs:

- `rtlgraph`: the command line. One file, with nothing to install next to it.
- `rtlgraph-gui`: the window. It needs OpenGL.

## Getting the programs

Every push builds and tests them on GitHub: open the latest run in the Actions tab and take `rtlgraph-linux-x86_64` or `rtlgraph-windows-x86_64` under Artifacts. Pushing a tag such as `v0.1.0` puts them on a release.

- **Linux:** `rtlgraph` is fully static and runs on any 64-bit Linux. `rtlgraph-gui` needs glibc 2.28 or later (RHEL 8, Ubuntu 20.04) and OpenGL.
- **Windows:** nothing to install.

Keep the two programs in the same folder, so that `rtlgraph` can open the window.

To build them yourself, with Rust installed, run `cargo build --release`. They end up in `target/release`. `cargo build --release -p rtlgraph` makes only the command line, which is much quicker.

## Command line

Sources are given as for a simulator: files, folders, `-f files.f`, `+incdir+`, `+define+`, `-I`, `-D`, `-y`, `-v`, `+libext+`, `+srcext+`.

```
rtlgraph -f rtl.f --tree                  instance tree of every top module
rtlgraph -f rtl.f --tree soc_top          of one module
rtlgraph -f rtl.f --ports sync_fifo       parameters and ports, with widths
rtlgraph -f rtl.f --detail soc_top        every instance pin's connection, and the internal logic
rtlgraph -f rtl.f --defines               macros the design uses
rtlgraph -f rtl.f --gen sync_fifo --out gen
rtlgraph rtl/ --check                     lines that look like instances but were not read
rtlgraph rtl/ --why rtl/old/x.sv          was this file read, and if not, why
rtlgraph -f rtl.f --warnings
```

`--force NAME[=VALUE]` and `--undef NAME` override macros. `rtlgraph --help` lists everything.

Without any of these options the window opens, if `rtlgraph-gui` is in the same folder. Otherwise, or with `--headless`, the instance tree is printed.

## Window

- Click a box for its ports, parameters and source. Double-click to go in, Backspace to go up.
- Click a pin or port to highlight its net. Routes go around the boxes.
- Wheel zooms, dragging moves, `F` fits.
- **Logic** shows assigns and always blocks as clouds, and plain copies as `pass`. **Wires** draws every net.
- **Defines**: double-click a macro to switch it on or off and read the design again.
- **Generate**: tick what you want, then copy or save it.
- **File** has sessions, the skip list, and export to SVG or TikZ.

## Skipping files and modules

A `.rtlgraphignore` in the current folder or a scanned folder lists what not to read, one entry per line, like a `.gitignore`:

```
stubs/
*_bb.v
rtl/old/*.sv
module:vendor_*
```

## What can be generated

For a module `M`: `M_pkg` with structs `M_in_t` and `M_out_t`, the interface `M_if`, converters between structs, interfaces and wires (`M_in_struct2wires`, `M_in_wires2struct`, `M_out_struct2wires`, `M_out_wires2struct`, `M_wire2struct`, `M_struct2wire`, `M_wire2if`, `M_if2wire`), wrappers (`M_struct_wrap`, `M_if_wrap`) and a TikZ symbol.

## Compared with the Python version

The command line gives the same output, and `tests/compare.sh` checks that on any design. The differences:

- There is no parse cache. `--no-cache` and `--clear-cache` are accepted and do nothing.
- In a file without preprocessor directives, a missing bracket only affects the module it is in. In the Python version it can hide the modules after it.
- In the window, the view is exported as SVG instead of PostScript, and Ctrl+O lets you type sources instead of picking files.

### Speed and memory

Made-up designs of about 12 MB: a gate-level netlist (one file, 130 blocks, about 200,000 instances) and an RTL project (5,288 files). Each number is a fresh process on a Core Ultra 7 258V laptop with Windows 11 and Python 3.14: the best time and the highest memory of the repeats.

| | Python | Python, cached | Rust |
|---|---|---|---|
| Netlist, `--tree` | 4.0 s, 793 MB | 0.57 s, 288 MB | 0.13 s, 39 MB |
| RTL, `--tree` | 7.9 s, 131 MB | 3.7 s, 303 MB | 1.0 s, 45 MB |
| Netlist, open the window | 4.9 s, 811 MB | | 0.47 s, 148 MB |
| RTL, open the window | 9.1 s, 181 MB | | 1.4 s, 143 MB |

Most of the RTL time is opening the 5,288 files.

## Tests

`cargo test` checks the full report on small designs against recordings made with the Python version. With a checkout of the Python version you can also run:

- `tests/compare.sh NAME sources...`: compare both on a design
- `tests/suite_compare.py`: compare both on every design in the Python test suite
- `tests/fuzz.py`: compare both on randomly damaged sources
- `tests/memory.sh`: load four designs up to 2,000 times in one process and fail if it keeps a single byte more (this one doesn't need the Python version)
- `tests/make_bench.py` and `tests/bench.py`: the benchmark

GitHub also runs the core tests under Miri, which finds invalid memory use, data races and leaks.

The comparisons need text and integers to match exactly, and real numbers to 9 digits (`tests/same.py`).

The layout is in three parts: `core` (parser, design database, generators), `cli` and `gui`.

## License

[MIT](LICENSE). Copyright (c) 2026 Aravind Raj Swaminathan (ararajs).
