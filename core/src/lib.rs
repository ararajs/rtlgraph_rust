//! Parser, design database and code generators behind rtlgraph.

pub mod check;
pub mod design;
pub mod expr;
pub mod filelist;
pub mod generate;
pub mod json;
pub mod kw;
pub mod lexer;
pub mod model;
pub mod parser;
pub mod pathutil;
pub mod preproc;
pub mod sym;
pub mod view;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
