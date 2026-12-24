// Read before the files that define what it uses.
`include "inc/guard.svh"
module a_top (input logic clk, output logic [`LATE_W-1:0] q);
  late_mod #(`include "inc/params.svh"
  ) u_late (.clk(clk), .q(q));
`ifdef LATE_ON
  late_mod u_on (.clk, .q());
`else
  late_mod u_off (.clk, .q());
`endif
  `UNKNOWN_CELL(x, y)
  loop_a u_loop ();
endmodule
module loop_a; loop_b u_b (); endmodule
module loop_b; loop_a u_a (); endmodule
module selfish; selfish u_again (); endmodule
module outer;
  module inner (input logic i); endmodule
  inner u_inner (.i(1'b0));
endmodule
