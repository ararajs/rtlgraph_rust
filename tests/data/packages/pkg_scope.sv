// Constants written as pkg::NAME, without an import.
module top (input logic [cfg_pkg::W-1:0] a, input logic [cfg_pkg::SUM-1:0] s,
            input cfg_pkg::word_t w, input logic [cfg_pkg::B:0] e, input logic [no_pkg::W-1:0] n,
            input logic [cfg_pkg::MISSING-1:0] m);
  localparam int P = cfg_pkg::W > 4 ? cfg_pkg::W * 2 : 1;
  sub #(.N(cfg_pkg::W + 1)) u_sub (.d());
endmodule
module sub #(parameter int N = 1) (input logic [N-1:0] d); endmodule
package cfg_pkg;
  import mid_pkg::*;
  parameter int W = base_pkg::BYTES * 8;
  parameter int SUM = cfg_pkg::W + MID;
  typedef enum logic [1:0] { A, B = 2 } e_t;
  typedef logic [base_pkg::BYTES-1:0] word_t;
endpackage
package mid_pkg; import base_pkg::*; import other_pkg::*; parameter int MID = BYTES + OTHER; endpackage
package other_pkg; import base_pkg::*; parameter int OTHER = BYTES; endpackage
package base_pkg; parameter int BYTES = 4; endpackage
package loop_a; parameter int X = loop_b::Y; endpackage
package loop_b; parameter int Y = loop_a::X; endpackage
