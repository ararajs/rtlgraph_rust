//! Built-in strings with fixed symbol numbers, and what the parser knows about them.

use crate::sym::Sym;

pub const STRS: &[&str] = &[
    "", "accept_on", "alias", "always", "always_comb", "always_ff", "always_latch", "and", "assert",
    "assign", "assume", "automatic", "before", "begin", "bind", "bins", "binsof", "bit", "break",
    "buf", "bufif0", "bufif1", "byte", "case", "casex", "casez", "cell", "chandle", "checker",
    "class", "clocking", "cmos", "config", "const", "constraint", "context", "continue", "cover",
    "covergroup", "coverpoint", "cross", "deassign", "default", "defparam", "design", "disable",
    "dist", "do", "edge", "else", "end", "endcase", "endchecker", "endclass", "endclocking",
    "endconfig", "endfunction", "endgenerate", "endgroup", "endinterface", "endmodule",
    "endpackage", "endprimitive", "endprogram", "endproperty", "endsequence", "endspecify",
    "endtable", "endtask", "enum", "event", "eventually", "expect", "export", "extends", "extern",
    "final", "first_match", "for", "force", "foreach", "forever", "fork", "forkjoin", "function",
    "generate", "genvar", "global", "highz0", "highz1", "if", "iff", "ifnone", "ignore_bins",
    "illegal_bins", "implements", "implies", "import", "incdir", "include", "initial", "inout",
    "input", "inside", "instance", "int", "integer", "interconnect", "interface", "intersect",
    "join", "join_any", "join_none", "large", "let", "liblist", "library", "local", "localparam",
    "logic", "longint", "macromodule", "matches", "medium", "modport", "module", "nand", "negedge",
    "nettype", "new", "nexttime", "nmos", "nor", "noshowcancelled", "not", "notif0", "notif1",
    "null", "or", "output", "package", "packed", "parameter", "pmos", "posedge", "primitive",
    "priority", "program", "property", "protected", "pull0", "pull1", "pulldown", "pullup",
    "pulsestyle_ondetect", "pulsestyle_onevent", "pure", "rand", "randc", "randcase",
    "randsequence", "rcmos", "real", "realtime", "ref", "reg", "reject_on", "release", "repeat",
    "restrict", "return", "rnmos", "rpmos", "rtran", "rtranif0", "rtranif1", "s_always",
    "s_eventually", "s_nexttime", "s_until", "s_until_with", "scalared", "sequence", "shortint",
    "shortreal", "showcancelled", "signed", "small", "soft", "solve", "specify", "specparam",
    "static", "string", "strong", "strong0", "strong1", "struct", "super", "supply0", "supply1",
    "sync_accept_on", "sync_reject_on", "table", "tagged", "task", "this", "throughout", "time",
    "timeprecision", "timeunit", "tran", "tranif0", "tranif1", "tri", "tri0", "tri1", "triand",
    "trior", "trireg", "type", "typedef", "union", "unique", "unique0", "unsigned", "until",
    "until_with", "untyped", "use", "uwire", "var", "vectored", "virtual", "void", "wait",
    "wait_order", "wand", "weak", "weak0", "weak1", "while", "wildcard", "wire", "with", "within",
    "wor", "xnor", "xor", "highz", "supply", "pull", "(", "[", "{", "'{", ")", "]", "}", ";", ",",
    ":", ".", ".*", "::", "#", "##", "@", "*", "=", "<=", "+=", "-=", "*=", "/=", "%=", "&=", "|=",
    "^=", "<<=", ">>=", "<<<=", ">>>=", "++", "--", "'", "?", "&&", "||", "+:", "-:", "!", "->",
    "<->", "{...}", "$", "ifdef", "ifndef", "elsif", "endif", "undef", "undefineall", "__FILE__",
    "__LINE__", "pragma", "$unit", "1", "accelerate", "autoexpand_vectornets", "begin_keywords",
    "celldefine", "default_decay_time", "default_nettype", "default_trireg_strength",
    "delay_mode_distributed", "delay_mode_path", "delay_mode_unit", "delay_mode_zero",
    "disable_portfaults", "enable_portfaults", "end_keywords", "endcelldefine", "expand_vectornets",
    "file", "line", "noaccelerate", "noexpand_vectornets", "noremove_gatenames",
    "noremove_netnames", "nosuppress_faults", "nounconnected_drive", "remove_gatenames",
    "remove_netnames", "resetall", "suppress_faults", "timescale", "unconnected_drive", "uselib",
];

pub const EMPTY: Sym = Sym(0);
pub const ACCEPT_ON: Sym = Sym(1);
pub const ALIAS: Sym = Sym(2);
pub const ALWAYS: Sym = Sym(3);
pub const ALWAYS_COMB: Sym = Sym(4);
pub const ALWAYS_FF: Sym = Sym(5);
pub const ALWAYS_LATCH: Sym = Sym(6);
pub const AND: Sym = Sym(7);
pub const ASSERT: Sym = Sym(8);
pub const ASSIGN: Sym = Sym(9);
pub const ASSUME: Sym = Sym(10);
pub const AUTOMATIC: Sym = Sym(11);
pub const BEFORE: Sym = Sym(12);
pub const BEGIN: Sym = Sym(13);
pub const BIND: Sym = Sym(14);
pub const BINS: Sym = Sym(15);
pub const BINSOF: Sym = Sym(16);
pub const BIT: Sym = Sym(17);
pub const BREAK: Sym = Sym(18);
pub const BUF: Sym = Sym(19);
pub const BUFIF0: Sym = Sym(20);
pub const BUFIF1: Sym = Sym(21);
pub const BYTE: Sym = Sym(22);
pub const CASE: Sym = Sym(23);
pub const CASEX: Sym = Sym(24);
pub const CASEZ: Sym = Sym(25);
pub const CELL: Sym = Sym(26);
pub const CHANDLE: Sym = Sym(27);
pub const CHECKER: Sym = Sym(28);
pub const CLASS: Sym = Sym(29);
pub const CLOCKING: Sym = Sym(30);
pub const CMOS: Sym = Sym(31);
pub const CONFIG: Sym = Sym(32);
pub const CONST: Sym = Sym(33);
pub const CONSTRAINT: Sym = Sym(34);
pub const CONTEXT: Sym = Sym(35);
pub const CONTINUE: Sym = Sym(36);
pub const COVER: Sym = Sym(37);
pub const COVERGROUP: Sym = Sym(38);
pub const COVERPOINT: Sym = Sym(39);
pub const CROSS: Sym = Sym(40);
pub const DEASSIGN: Sym = Sym(41);
pub const DEFAULT: Sym = Sym(42);
pub const DEFPARAM: Sym = Sym(43);
pub const DESIGN: Sym = Sym(44);
pub const DISABLE: Sym = Sym(45);
pub const DIST: Sym = Sym(46);
pub const DO: Sym = Sym(47);
pub const EDGE: Sym = Sym(48);
pub const ELSE: Sym = Sym(49);
pub const END: Sym = Sym(50);
pub const ENDCASE: Sym = Sym(51);
pub const ENDCHECKER: Sym = Sym(52);
pub const ENDCLASS: Sym = Sym(53);
pub const ENDCLOCKING: Sym = Sym(54);
pub const ENDCONFIG: Sym = Sym(55);
pub const ENDFUNCTION: Sym = Sym(56);
pub const ENDGENERATE: Sym = Sym(57);
pub const ENDGROUP: Sym = Sym(58);
pub const ENDINTERFACE: Sym = Sym(59);
pub const ENDMODULE: Sym = Sym(60);
pub const ENDPACKAGE: Sym = Sym(61);
pub const ENDPRIMITIVE: Sym = Sym(62);
pub const ENDPROGRAM: Sym = Sym(63);
pub const ENDPROPERTY: Sym = Sym(64);
pub const ENDSEQUENCE: Sym = Sym(65);
pub const ENDSPECIFY: Sym = Sym(66);
pub const ENDTABLE: Sym = Sym(67);
pub const ENDTASK: Sym = Sym(68);
pub const ENUM: Sym = Sym(69);
pub const EVENT: Sym = Sym(70);
pub const EVENTUALLY: Sym = Sym(71);
pub const EXPECT: Sym = Sym(72);
pub const EXPORT: Sym = Sym(73);
pub const EXTENDS: Sym = Sym(74);
pub const EXTERN: Sym = Sym(75);
pub const FINAL: Sym = Sym(76);
pub const FIRST_MATCH: Sym = Sym(77);
pub const FOR: Sym = Sym(78);
pub const FORCE: Sym = Sym(79);
pub const FOREACH: Sym = Sym(80);
pub const FOREVER: Sym = Sym(81);
pub const FORK: Sym = Sym(82);
pub const FORKJOIN: Sym = Sym(83);
pub const FUNCTION: Sym = Sym(84);
pub const GENERATE: Sym = Sym(85);
pub const GENVAR: Sym = Sym(86);
pub const GLOBAL: Sym = Sym(87);
pub const HIGHZ0: Sym = Sym(88);
pub const HIGHZ1: Sym = Sym(89);
pub const IF: Sym = Sym(90);
pub const IFF: Sym = Sym(91);
pub const IFNONE: Sym = Sym(92);
pub const IGNORE_BINS: Sym = Sym(93);
pub const ILLEGAL_BINS: Sym = Sym(94);
pub const IMPLEMENTS: Sym = Sym(95);
pub const IMPLIES: Sym = Sym(96);
pub const IMPORT: Sym = Sym(97);
pub const INCDIR: Sym = Sym(98);
pub const INCLUDE: Sym = Sym(99);
pub const INITIAL: Sym = Sym(100);
pub const INOUT: Sym = Sym(101);
pub const INPUT: Sym = Sym(102);
pub const INSIDE: Sym = Sym(103);
pub const INSTANCE: Sym = Sym(104);
pub const INT: Sym = Sym(105);
pub const INTEGER: Sym = Sym(106);
pub const INTERCONNECT: Sym = Sym(107);
pub const INTERFACE: Sym = Sym(108);
pub const INTERSECT: Sym = Sym(109);
pub const JOIN: Sym = Sym(110);
pub const JOIN_ANY: Sym = Sym(111);
pub const JOIN_NONE: Sym = Sym(112);
pub const LARGE: Sym = Sym(113);
pub const LET: Sym = Sym(114);
pub const LIBLIST: Sym = Sym(115);
pub const LIBRARY: Sym = Sym(116);
pub const LOCAL: Sym = Sym(117);
pub const LOCALPARAM: Sym = Sym(118);
pub const LOGIC: Sym = Sym(119);
pub const LONGINT: Sym = Sym(120);
pub const MACROMODULE: Sym = Sym(121);
pub const MATCHES: Sym = Sym(122);
pub const MEDIUM: Sym = Sym(123);
pub const MODPORT: Sym = Sym(124);
pub const MODULE: Sym = Sym(125);
pub const NAND: Sym = Sym(126);
pub const NEGEDGE: Sym = Sym(127);
pub const NETTYPE: Sym = Sym(128);
pub const NEW: Sym = Sym(129);
pub const NEXTTIME: Sym = Sym(130);
pub const NMOS: Sym = Sym(131);
pub const NOR: Sym = Sym(132);
pub const NOSHOWCANCELLED: Sym = Sym(133);
pub const NOT: Sym = Sym(134);
pub const NOTIF0: Sym = Sym(135);
pub const NOTIF1: Sym = Sym(136);
pub const NULL: Sym = Sym(137);
pub const OR: Sym = Sym(138);
pub const OUTPUT: Sym = Sym(139);
pub const PACKAGE: Sym = Sym(140);
pub const PACKED: Sym = Sym(141);
pub const PARAMETER: Sym = Sym(142);
pub const PMOS: Sym = Sym(143);
pub const POSEDGE: Sym = Sym(144);
pub const PRIMITIVE: Sym = Sym(145);
pub const PRIORITY: Sym = Sym(146);
pub const PROGRAM: Sym = Sym(147);
pub const PROPERTY: Sym = Sym(148);
pub const PROTECTED: Sym = Sym(149);
pub const PULL0: Sym = Sym(150);
pub const PULL1: Sym = Sym(151);
pub const PULLDOWN: Sym = Sym(152);
pub const PULLUP: Sym = Sym(153);
pub const PULSESTYLE_ONDETECT: Sym = Sym(154);
pub const PULSESTYLE_ONEVENT: Sym = Sym(155);
pub const PURE: Sym = Sym(156);
pub const RAND: Sym = Sym(157);
pub const RANDC: Sym = Sym(158);
pub const RANDCASE: Sym = Sym(159);
pub const RANDSEQUENCE: Sym = Sym(160);
pub const RCMOS: Sym = Sym(161);
pub const REAL: Sym = Sym(162);
pub const REALTIME: Sym = Sym(163);
pub const REF: Sym = Sym(164);
pub const REG: Sym = Sym(165);
pub const REJECT_ON: Sym = Sym(166);
pub const RELEASE: Sym = Sym(167);
pub const REPEAT: Sym = Sym(168);
pub const RESTRICT: Sym = Sym(169);
pub const RETURN: Sym = Sym(170);
pub const RNMOS: Sym = Sym(171);
pub const RPMOS: Sym = Sym(172);
pub const RTRAN: Sym = Sym(173);
pub const RTRANIF0: Sym = Sym(174);
pub const RTRANIF1: Sym = Sym(175);
pub const S_ALWAYS: Sym = Sym(176);
pub const S_EVENTUALLY: Sym = Sym(177);
pub const S_NEXTTIME: Sym = Sym(178);
pub const S_UNTIL: Sym = Sym(179);
pub const S_UNTIL_WITH: Sym = Sym(180);
pub const SCALARED: Sym = Sym(181);
pub const SEQUENCE: Sym = Sym(182);
pub const SHORTINT: Sym = Sym(183);
pub const SHORTREAL: Sym = Sym(184);
pub const SHOWCANCELLED: Sym = Sym(185);
pub const SIGNED: Sym = Sym(186);
pub const SMALL: Sym = Sym(187);
pub const SOFT: Sym = Sym(188);
pub const SOLVE: Sym = Sym(189);
pub const SPECIFY: Sym = Sym(190);
pub const SPECPARAM: Sym = Sym(191);
pub const STATIC: Sym = Sym(192);
pub const STRING: Sym = Sym(193);
pub const STRONG: Sym = Sym(194);
pub const STRONG0: Sym = Sym(195);
pub const STRONG1: Sym = Sym(196);
pub const STRUCT: Sym = Sym(197);
pub const SUPER: Sym = Sym(198);
pub const SUPPLY0: Sym = Sym(199);
pub const SUPPLY1: Sym = Sym(200);
pub const SYNC_ACCEPT_ON: Sym = Sym(201);
pub const SYNC_REJECT_ON: Sym = Sym(202);
pub const TABLE: Sym = Sym(203);
pub const TAGGED: Sym = Sym(204);
pub const TASK: Sym = Sym(205);
pub const THIS: Sym = Sym(206);
pub const THROUGHOUT: Sym = Sym(207);
pub const TIME: Sym = Sym(208);
pub const TIMEPRECISION: Sym = Sym(209);
pub const TIMEUNIT: Sym = Sym(210);
pub const TRAN: Sym = Sym(211);
pub const TRANIF0: Sym = Sym(212);
pub const TRANIF1: Sym = Sym(213);
pub const TRI: Sym = Sym(214);
pub const TRI0: Sym = Sym(215);
pub const TRI1: Sym = Sym(216);
pub const TRIAND: Sym = Sym(217);
pub const TRIOR: Sym = Sym(218);
pub const TRIREG: Sym = Sym(219);
pub const TYPE: Sym = Sym(220);
pub const TYPEDEF: Sym = Sym(221);
pub const UNION: Sym = Sym(222);
pub const UNIQUE: Sym = Sym(223);
pub const UNIQUE0: Sym = Sym(224);
pub const UNSIGNED: Sym = Sym(225);
pub const UNTIL: Sym = Sym(226);
pub const UNTIL_WITH: Sym = Sym(227);
pub const UNTYPED: Sym = Sym(228);
pub const USE: Sym = Sym(229);
pub const UWIRE: Sym = Sym(230);
pub const VAR: Sym = Sym(231);
pub const VECTORED: Sym = Sym(232);
pub const VIRTUAL: Sym = Sym(233);
pub const VOID: Sym = Sym(234);
pub const WAIT: Sym = Sym(235);
pub const WAIT_ORDER: Sym = Sym(236);
pub const WAND: Sym = Sym(237);
pub const WEAK: Sym = Sym(238);
pub const WEAK0: Sym = Sym(239);
pub const WEAK1: Sym = Sym(240);
pub const WHILE: Sym = Sym(241);
pub const WILDCARD: Sym = Sym(242);
pub const WIRE: Sym = Sym(243);
pub const WITH: Sym = Sym(244);
pub const WITHIN: Sym = Sym(245);
pub const WOR: Sym = Sym(246);
pub const XNOR: Sym = Sym(247);
pub const XOR: Sym = Sym(248);
pub const HIGHZ: Sym = Sym(249);
pub const SUPPLY: Sym = Sym(250);
pub const PULL: Sym = Sym(251);
pub const LPAREN: Sym = Sym(252);
pub const LBRACK: Sym = Sym(253);
pub const LBRACE: Sym = Sym(254);
pub const TICKBRACE: Sym = Sym(255);
pub const RPAREN: Sym = Sym(256);
pub const RBRACK: Sym = Sym(257);
pub const RBRACE: Sym = Sym(258);
pub const SEMI: Sym = Sym(259);
pub const COMMA: Sym = Sym(260);
pub const COLON: Sym = Sym(261);
pub const DOT: Sym = Sym(262);
pub const DOTSTAR: Sym = Sym(263);
pub const COLON2: Sym = Sym(264);
pub const HASH: Sym = Sym(265);
pub const HASH2: Sym = Sym(266);
pub const AT: Sym = Sym(267);
pub const STAR: Sym = Sym(268);
pub const EQ: Sym = Sym(269);
pub const LE: Sym = Sym(270);
pub const ADDEQ: Sym = Sym(271);
pub const SUBEQ: Sym = Sym(272);
pub const MULEQ: Sym = Sym(273);
pub const DIVEQ: Sym = Sym(274);
pub const MODEQ: Sym = Sym(275);
pub const ANDEQ: Sym = Sym(276);
pub const OREQ: Sym = Sym(277);
pub const XOREQ: Sym = Sym(278);
pub const SHLEQ: Sym = Sym(279);
pub const SHREQ: Sym = Sym(280);
pub const ASHLEQ: Sym = Sym(281);
pub const ASHREQ: Sym = Sym(282);
pub const INC: Sym = Sym(283);
pub const DEC: Sym = Sym(284);
pub const TICK: Sym = Sym(285);
pub const QUEST: Sym = Sym(286);
pub const AND2: Sym = Sym(287);
pub const OR2: Sym = Sym(288);
pub const PLUSCOLON: Sym = Sym(289);
pub const MINUSCOLON: Sym = Sym(290);
pub const BANG: Sym = Sym(291);
pub const ARROW: Sym = Sym(292);
pub const IFF2: Sym = Sym(293);
pub const BRACES: Sym = Sym(294);
pub const DOLLAR: Sym = Sym(295);
pub const IFDEF: Sym = Sym(296);
pub const IFNDEF: Sym = Sym(297);
pub const ELSIF: Sym = Sym(298);
pub const ENDIF: Sym = Sym(299);
pub const UNDEF: Sym = Sym(300);
pub const UNDEFINEALL: Sym = Sym(301);
pub const FILE: Sym = Sym(302);
pub const LINE: Sym = Sym(303);
pub const PRAGMA: Sym = Sym(304);
pub const UNIT_SCOPE: Sym = Sym(305);
pub const ONE: Sym = Sym(306);

pub const F_DIRECTION: u32 = 1 << 0;
pub const F_NET: u32 = 1 << 1;
pub const F_DATA: u32 = 1 << 2;
pub const F_PREFIX: u32 = 1 << 3;
pub const F_GATE: u32 = 1 << 4;
pub const F_PROC: u32 = 1 << 5;
pub const F_TO_SEMI: u32 = 1 << 6;
pub const F_ASSERT: u32 = 1 << 7;
pub const F_UNIT: u32 = 1 << 8;
pub const F_END_UNIT: u32 = 1 << 9;
pub const F_KEYWORD: u32 = 1 << 10;
pub const F_CONFIG: u32 = 1 << 11;
pub const F_OPEN: u32 = 1 << 12;
pub const F_CLOSE: u32 = 1 << 13;
pub const F_ASSIGN_OP: u32 = 1 << 14;
pub const F_SEG_BREAK: u32 = 1 << 15;
pub const F_CONTROL: u32 = 1 << 16;
pub const F_PASS_OP: u32 = 1 << 17;
pub const F_DIM_SPACE: u32 = 1 << 18;
pub const F_SPACED: u32 = 1 << 19;
pub const F_SKIP_LINE: u32 = 1 << 20;
pub const F_STRENGTH: u32 = 1 << 21;

static FLAGS: [u32; 338] = [
    0, 1024, 1088, 1056, 1056, 1056, 1056, 1040, 1152, 1088, 1152, 1032, 1024, 33792, 1088, 1024,
    1024, 263172, 1024, 1040, 1040, 1040, 263172, 66560, 66560, 66560, 3072, 1028, 1280, 1024, 1024,
    1040, 1024, 1032, 1088, 1024, 1024, 1152, 1024, 1024, 1024, 1024, 33856, 1088, 3072, 1024, 1088,
    1024, 1024, 33792, 33792, 33792, 1536, 1024, 1024, 1024, 1024, 1024, 1024, 1536, 1536, 1536,
    1536, 1536, 1024, 1024, 1024, 1024, 1024, 1028, 1028, 1024, 1152, 1088, 1024, 1088, 1056, 1024,
    66560, 1024, 66560, 1024, 33792, 1024, 1024, 1024, 1088, 1088, 2098176, 2098176, 66560, 1024,
    1024, 1024, 1024, 1024, 1024, 1024, 3072, 3072, 1056, 1025, 1025, 1024, 3072, 263172, 263172,
    1026, 1280, 1024, 33792, 33792, 33792, 1024, 1088, 3072, 3072, 1024, 1024, 263172, 1028, 1280,
    1024, 1024, 1024, 1280, 1040, 1024, 1088, 1024, 1024, 1040, 1040, 1088, 1040, 1040, 1040, 1024,
    1040, 1025, 1024, 1024, 1024, 1040, 1024, 1024, 1024, 1280, 1024, 1024, 2098176, 2098176, 1040,
    1040, 1088, 1088, 1088, 1032, 1032, 66560, 1024, 1040, 1028, 1028, 1025, 263172, 1024, 1024,
    66560, 1152, 1024, 1040, 1040, 1040, 1040, 1040, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1028,
    1028, 1088, 263172, 1024, 1024, 1024, 1024, 1088, 1032, 1028, 1024, 2098176, 2098176, 1028,
    1024, 2098178, 2098178, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1028, 1088, 1088, 1040, 1040,
    1040, 263170, 1026, 1026, 1026, 1026, 1026, 1024, 1024, 1028, 1024, 1024, 263172, 1024, 1024,
    1024, 3072, 263170, 263176, 1024, 1088, 1028, 66560, 1024, 263170, 1024, 2098176, 2098176,
    66560, 1024, 263170, 1024, 1024, 263170, 1040, 1040, 0, 0, 0, 4096, 135168, 135168, 4096, 8192,
    139264, 139264, 0, 131072, 131072, 131072, 0, 131072, 0, 0, 0, 0, 540672, 16384, 16384, 16384,
    16384, 16384, 16384, 16384, 16384, 16384, 16384, 16384, 16384, 16384, 0, 0, 0, 524288, 524288,
    524288, 131072, 131072, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1048576, 1048576,
    1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576,
    1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576,
    1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576, 1048576,
];

/// The `F_*` properties of a string (0 for anything not built in).
#[inline]
pub fn flags(s: Sym) -> u32 {
    if (s.0 as usize) < FLAGS.len() {
        FLAGS[s.0 as usize]
    } else {
        0
    }
}

#[inline]
pub fn has(s: Sym, f: u32) -> bool {
    flags(s) & f != 0
}

/// Is this word reserved?  (Looks the text up; for code that has no `Sym`.)
pub fn is_keyword(s: &str) -> bool {
    word_flags(s) & F_KEYWORD != 0
}

pub fn word_flags(s: &str) -> u32 {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static M: OnceLock<HashMap<&'static str, u32>> = OnceLock::new();
    *M.get_or_init(|| STRS.iter().copied().zip(FLAGS.iter().copied()).collect()).get(s).unwrap_or(&0)
}

/// The keyword that ends a block, if `s` starts one.
pub fn block_end(s: Sym) -> Option<Sym> {
    Some(match s {
        FUNCTION => ENDFUNCTION,
        TASK => ENDTASK,
        CLASS => ENDCLASS,
        COVERGROUP => ENDGROUP,
        PROPERTY => ENDPROPERTY,
        SEQUENCE => ENDSEQUENCE,
        CLOCKING => ENDCLOCKING,
        SPECIFY => ENDSPECIFY,
        TABLE => ENDTABLE,
        RANDSEQUENCE => ENDSEQUENCE,
        CONFIG => ENDCONFIG,
        CHECKER => ENDCHECKER,
        PROGRAM => ENDPROGRAM,
        PRIMITIVE => ENDPRIMITIVE,
        PACKAGE => ENDPACKAGE,
        MODULE => ENDMODULE,
        MACROMODULE => ENDMODULE,
        INTERFACE => ENDINTERFACE,
        _ => return None,
    })
}
