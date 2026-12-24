"""Write the benchmark designs: a gate-level netlist and an RTL project.

    python3 make_bench.py FOLDER [MEGABYTES]        (default 12)

FOLDER/netlist/netlist.v and FOLDER/rtl/ (many files, with rtl.f).  Always the same
for the same size.
"""
import os
import random
import sys

CELLS = [("NAND2X1", "A B", "Y"), ("NOR2X1", "A B", "Y"), ("INVX2", "A", "Y"), ("AOI22X1", "A B C D", "Y"),
         ("XOR2X1", "A B", "Y"), ("MUX2X1", "A B S", "Y"), ("DFFRX1", "D CK RN", "Q QN"), ("BUFX4", "A", "Y")]


def netlist(path, size):
    r = random.Random(1)
    done, blocks = 0, []
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        def w(s):
            f.write(s)
            return len(s)
        done += w("`timescale 1ns/1ps\n// gate-level netlist for benchmarking\n")
        for c, ins, outs in CELLS:
            ports = ins.split() + outs.split()
            done += w("module %s (%s);\n%s%s\nendmodule\n" % (
                c, ", ".join(ports), "".join("  input %s;\n" % p for p in ins.split()),
                "".join("  output %s;\n" % p for p in outs.split())))
        while done < size * 0.985:
            name = "blk_%d" % len(blocks)
            blocks.append(name)
            n = r.randrange(800, 2400)
            done += w("\nmodule %s ( clk, rst_n, din, dout );\n  input clk, rst_n;\n  input [31:0] din;\n"
                      "  output [31:0] dout;\n" % name)
            for k in range(0, n, 8):
                done += w("  wire " + ", ".join("n%d" % j for j in range(k, min(k + 8, n))) + ";\n")
            net = lambda: "din[%d]" % r.randrange(32) if r.random() < .05 else "n%d" % r.randrange(n)
            for k in range(n):
                c, ins, outs = r.choice(CELLS)
                pins = [".%s(%s)" % (p, {"CK": "clk", "RN": "rst_n"}.get(p) or net()) for p in ins.split()]
                pins.append(".%s(n%d)" % (outs.split()[0], k))
                inst = "\\core/u_reg[%d] " % k if c.startswith("DFF") else "U%d" % k
                done += w("  %s %s ( %s );\n" % (c, inst, ", ".join(pins)))
            for k in range(32):
                done += w("  assign dout[%d] = n%d;\n" % (k, r.randrange(n)))
            done += w("endmodule\n")
        w("\nmodule chip_top ( clk, rst_n, din, dout );\n  input clk, rst_n;\n  input [31:0] din;\n"
          "  output [31:0] dout;\n")
        for k in range(len(blocks) + 1):
            w("  wire [31:0] bus_%d;\n" % k)
        w("  assign bus_0 = din;\n  assign dout = bus_%d;\n" % len(blocks))
        for k, b in enumerate(blocks):
            w("  %s u_%s ( .clk(clk), .rst_n(rst_n), .din(bus_%d), .dout(bus_%d) );\n" % (b, b, k, k + 1))
        w("endmodule\n")


PKG = """package proj_pkg;
  parameter int ADDR_W = 32;
  parameter int DATA_W = 64;
  typedef enum logic [1:0] { IDLE, REQ, BUSY, DONE } state_t;
  typedef struct packed { logic [ADDR_W-1:0] addr; logic [DATA_W-1:0] data; logic [7:0] strb; logic we; } req_t;
  typedef struct packed { logic [DATA_W-1:0] data; logic err; } rsp_t;
endpackage
"""
IFACE = """interface bus_if (input logic clk);
  import proj_pkg::*;
  req_t req; rsp_t rsp; logic valid, ready;
  modport master (output req, valid, input rsp, ready);
  modport slave  (input req, valid, output rsp, ready);
endinterface
"""
LEAF = """// Block {n}: request pipeline with a small state machine
`include "defs.svh"

module unit_{n}
  import proj_pkg::*;
#(
  parameter int DEPTH = {depth},
  parameter int WIDTH = {width},
  localparam int CNT_W = $clog2(DEPTH + 1)
) (
  input  logic              clk,
  input  logic              rst_n,
  input  logic              in_valid,
  output logic              in_ready,
  input  req_t              in_req,
  output rsp_t              out_rsp,
  output logic              out_valid,
  input  logic [WIDTH-1:0]  cfg,
`ifdef HAS_DEBUG
  output logic [31:0]       dbg,
`endif
  output logic [CNT_W-1:0]  count
);
  state_t state_q, state_d;
  logic [WIDTH-1:0] stage [DEPTH];
  logic push, pop, full, empty;

  assign push     = in_valid && in_ready;
  assign pop      = !empty && (state_q == BUSY);
  assign in_ready = !full;
  assign full     = count == CNT_W'(DEPTH);
  assign empty    = count == '0;

  always_comb begin : next_state
    state_d = state_q;
    unique case (state_q)
      IDLE: if (in_valid) state_d = REQ;
      REQ:  if (cfg[{bit}]) state_d = BUSY; else state_d = IDLE;
      BUSY: begin
        if (empty) state_d = DONE;
        else if (full && !pop) state_d = BUSY;
      end
      default: state_d = IDLE;
    endcase
  end

  `FF(state_q, state_d, IDLE)
  `FF(count, count + CNT_W'(push) - CNT_W'(pop), '0)

  always_ff @(posedge clk or negedge rst_n) begin : p_out
    if (!rst_n) begin
      out_valid <= 1'b0;
      out_rsp   <= '0;
    end else begin
      out_valid <= pop;
      out_rsp.data <= {{stage[0][31:0], in_req.data[31:0] ^ 32'h{hexa}}};
      out_rsp.err  <= |in_req.strb & cfg[0];
    end
  end

  for (genvar i = 0; i < DEPTH; i++) begin : g_stage
    always_ff @(posedge clk)
      if (push) stage[i] <= (i == 0) ? in_req.data[WIDTH-1:0] : stage[(i == 0) ? 0 : i-1];
  end
{kids}
`ifdef HAS_DEBUG
  assign dbg = {{16'(count), 14'd0, state_q}};
`endif
`ifndef SYNTHESIS
  assert property (@(posedge clk) disable iff (!rst_n) full |-> !push)
    else $error("push into a full unit_{n}");
`endif
endmodule
"""
KID = """
  rsp_t k{k}_rsp; logic k{k}_ready, k{k}_valid;
  unit_{m} #(.DEPTH({d}), .WIDTH(WIDTH)) u_child_{k} (
    .clk, .rst_n,
    .in_valid  (push && cfg[{b}]),
    .in_ready  (k{k}_ready),
    .in_req    (in_req),
    .out_rsp   (k{k}_rsp),
    .out_valid (k{k}_valid),
    .cfg       (cfg ^ {{WIDTH{{1'b{one}}}}}),
`ifdef HAS_DEBUG
    .dbg       (),
`endif
    .count     ()
  );
"""


def rtl(folder, size):
    r = random.Random(2)
    os.makedirs(folder + "/inc", exist_ok=True)

    def put(name, text):
        with open(folder + "/" + name, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        return len(text)
    put("inc/defs.svh", "`ifndef DEFS_SVH\n`define DEFS_SVH\n`define HAS_DEBUG\n`define FF(q, d, rst) \\\n"
        "  always_ff @(posedge clk or negedge rst_n) \\\n    if (!rst_n) q <= rst; \\\n    else q <= d;\n`endif\n")
    put("proj_pkg.sv", PKG)
    put("bus_if.sv", IFACE)
    names, done, n = [], 0, 0
    while done < size:
        # children come from later blocks, so the tree is deep but has no loops; how many
        # there will be isn't known yet, so aim a little ahead and add those afterwards
        kids = "" if n % 3 else "".join(
            KID.format(k=k, m=n + 1 + r.randrange(2), d=r.choice((2, 4, 8)), b=r.randrange(8), one=r.randrange(2))
            for k in range(r.randrange(1, 4)))
        done += put("unit_%d.sv" % n, LEAF.format(
            n=n, depth=r.choice((4, 8, 16)), width=r.choice((32, 48, 64)), bit=r.randrange(8),
            hexa="%08x" % r.getrandbits(32), kids=kids))
        names.append(n)
        n += 1
    for extra in (n, n + 1):
        put("unit_%d.sv" % extra, LEAF.format(n=extra, depth=4, width=32, bit=1, hexa="0", kids=""))
        names.append(extra)
    with open(folder + "/soc.sv", "w", encoding="utf-8", newline="\n") as f:
        f.write("module soc import proj_pkg::*; (input logic clk, rst_n, input req_t req, output rsp_t rsp);\n"
                "  bus_if u_bus (.clk(clk));\n")
        for k in range(0, n, 3):
            f.write("  unit_%d #(.WIDTH(64)) u_%d (.clk, .rst_n, .in_valid(req.we), .in_req(req), .in_ready(), "
                    ".out_rsp(), .out_valid(), .cfg(req.data), .count());\n" % (k, k))
        f.write("endmodule\n")
    with open(folder + "/rtl.f", "w", encoding="utf-8", newline="\n") as f:
        f.write("+incdir+inc\nproj_pkg.sv\nbus_if.sv\nsoc.sv\n" + "".join("unit_%d.sv\n" % k for k in names))


def main():
    out = sys.argv[1]
    size = int(float(sys.argv[2] if len(sys.argv) > 2 else 12) * 1e6)
    os.makedirs(out + "/netlist", exist_ok=True)
    netlist(out + "/netlist/netlist.v", size)
    rtl(out + "/rtl", size)
    for d in ("netlist", "rtl"):
        fs = [os.path.join(p, f) for p, _, v in os.walk(os.path.join(out, d)) for f in v]
        print("%-8s %5.1f MB in %d file(s)" % (d, sum(map(os.path.getsize, fs)) / 1e6, len(fs)))


main()
