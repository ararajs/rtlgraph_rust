`define LATE_W 12
`define LATE_ON
module late_mod #(parameter int W = 4, D = W * 2) (input logic clk, output logic [W-1:0] q);
  localparam logic [255:0] KEY = 256'hdeadbeef_00000000_00000000_00000000_00000000_00000000_00000000_00000001;
  always_ff @(posedge clk) q <= q + 1'b1;
endmodule
