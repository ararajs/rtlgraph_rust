//! Plain data for parsed design units.

use crate::sym::{Sym, NONE};

#[derive(Clone, Debug)]
pub struct Port {
    pub name: Sym,
    /// input / output / inout / ref, or NONE (interface / unknown)
    pub direction: Sym,
    pub dtype: Sym,
    pub packed: Vec<Sym>,
    pub unpacked: Vec<Sym>,
    pub modport: Sym,
    pub is_interface: bool,
    pub file: Sym,
    pub line: u32,
    pub cond: Sym,
}

impl Port {
    pub fn new(name: Sym, direction: Sym, file: Sym, line: u32, cond: Sym) -> Port {
        Port {
            name, direction, file, line, cond,
            dtype: Sym(0), packed: vec![], unpacked: vec![], modport: NONE, is_interface: false,
        }
    }
    pub fn type_text(&self) -> String {
        let mut t = self.dtype.str().to_string();
        if self.is_interface && !self.modport.is_empty() {
            t = format!("{}.{}", self.dtype, self.modport);
        }
        if !self.packed.is_empty() {
            if !t.is_empty() {
                t.push(' ');
            }
            t += &cat(&self.packed);
        }
        t
    }
    pub fn direction_text(&self) -> &'static str {
        if self.direction.is_empty() {
            if self.is_interface { "interface" } else { "?" }
        } else {
            self.direction.str()
        }
    }
}

/// Dimensions written after each other: [3:0][1:0]
pub fn cat(v: &[Sym]) -> String {
    v.iter().map(|s| s.str()).collect()
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Sym,
    pub local: bool,
    pub dtype: Sym,
    pub value: Sym,
    pub is_type: bool,
}

/// One instance.  Connections and parameters live in the unit's `pool`.
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    pub type_name: Sym,
    pub name: Sym,
    pub array: Sym,
    pub gen: Sym,
    pub cond: Sym,
    pub file: Sym,
    pub line: u32,
    pub conn_at: u32,
    pub conn_n: u32,
    pub param_at: u32,
    pub param_n: u16,
    pub is_gate: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TdKind {
    Struct,
    Union,
    Enum,
    Alias,
}

#[derive(Clone, Debug)]
pub struct Member {
    pub dtype: Sym,
    pub packed: Vec<Sym>,
    pub name: Sym,
    pub unpacked: Vec<Sym>,
}

#[derive(Clone, Debug)]
pub struct Typedef {
    pub name: Sym,
    pub kind: TdKind,
    pub packed: bool,
    pub members: Vec<Member>,
    pub base: Sym,
    pub items: Vec<Sym>,
    /// package or module name, or "$unit"
    pub scope: Sym,
    pub file: Sym,
    pub line: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LogicKind {
    Pass,
    Const,
    Assign,
    Comb,
    Ff,
    Latch,
}

impl LogicKind {
    pub fn text(self) -> &'static str {
        match self {
            LogicKind::Pass => "pass",
            LogicKind::Const => "const",
            LogicKind::Assign => "assign",
            LogicKind::Comb => "comb",
            LogicKind::Ff => "ff",
            LogicKind::Latch => "latch",
        }
    }
}

/// One continuous assign or one always block.
#[derive(Clone, Debug)]
pub struct Logic {
    pub kind: LogicKind,
    pub label: Sym,
    pub reads: Box<[Sym]>,
    pub writes: Box<[Sym]>,
    pub clocks: Box<[Sym]>,
    /// names used only as an index: a pass-through with a signal index is really a mux
    pub sel: Box<[Sym]>,
    pub text: Sym,
    pub gen: Sym,
    pub file: Sym,
    pub line: u32,
    pub cond: Sym,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnitKind {
    Module,
    Interface,
    Program,
    Checker,
    Package,
    Udp,
}

impl UnitKind {
    pub fn text(self) -> &'static str {
        match self {
            UnitKind::Module => "module",
            UnitKind::Interface => "interface",
            UnitKind::Program => "program",
            UnitKind::Checker => "checker",
            UnitKind::Package => "package",
            UnitKind::Udp => "udp",
        }
    }
}

pub type Modport = (Sym, Vec<(Sym, Sym)>);

#[derive(Clone, Debug)]
pub struct Unit {
    pub name: Sym,
    pub kind: UnitKind,
    pub file: Sym,
    pub line: u32,
    pub end_line: u32,
    pub cond: Sym,
    pub ansi: bool,
    pub params: Vec<Param>,
    pub ports: Vec<Port>,
    pub instances: Vec<Instance>,
    /// (name, expression) pairs of every connection and parameter override; the name is
    /// NONE when positional and "*" for `.*`
    pub pool: Vec<(Sym, Sym)>,
    pub typedefs: Vec<Typedef>,
    pub imports: Vec<Sym>,
    pub signals: Vec<Port>,
    pub modports: Vec<Modport>,
    pub logic: Vec<Logic>,
}

impl Unit {
    pub fn new(name: Sym, kind: UnitKind, file: Sym, line: u32, cond: Sym) -> Unit {
        Unit {
            name, kind, file, line, end_line: line, cond, ansi: true,
            params: vec![], ports: vec![], instances: vec![], pool: vec![], typedefs: vec![],
            imports: vec![], signals: vec![], modports: vec![], logic: vec![],
        }
    }
    pub fn conns(&self, i: &Instance) -> &[(Sym, Sym)] {
        &self.pool[i.conn_at as usize..(i.conn_at + i.conn_n) as usize]
    }
    pub fn inst_params(&self, i: &Instance) -> &[(Sym, Sym)] {
        &self.pool[i.param_at as usize..i.param_at as usize + i.param_n as usize]
    }
    pub fn has_interface_ports(&self) -> bool {
        self.ports.iter().any(|p| p.is_interface)
    }
    /// How much there is inside; 0 for a stub.
    pub fn content(&self) -> usize {
        self.instances.len() + self.logic.len() + self.typedefs.len()
    }
    pub fn shrink(&mut self) {
        self.instances.shrink_to_fit();
        self.pool.shrink_to_fit();
        self.ports.shrink_to_fit();
        self.logic.shrink_to_fit();
    }
}
