// SystemVerilog arithmetic in parameters and widths.
module numbers #(
  parameter real R = 4,
  parameter      RATIO = 10 / R,
  parameter int  HALF = 5 / 2.0, NEG = -7 / 2, REM = -7 % 3,
  parameter      TINY = 2e-9, NOISE = 0.1 + 0.2, THIRD = 1.0 / 3,
  parameter int  EN = 0, W = EN ? 16 : 8
) (
  input logic [(EN ? 4 : 2) * W - 1 : 0] a,
  input logic [W > 4 ? W - 1 : 3 : 0]    b,
  input logic [W / 3.0 : 0]              c,
  input logic [!EN + 1 : 0]              d
);
  numbers #(.R(2.5), .EN(1), .HALF(1.5)) u_other (.a(), .b(), .c(), .d());
endmodule
