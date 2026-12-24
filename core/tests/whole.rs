//! One small design from files to generated code.  Short enough to run under Miri.

use rtlgraph_core::design::Design;
use rtlgraph_core::filelist::{args_of, parse_args};
use rtlgraph_core::generate::{Generator, GENERATORS};
use rtlgraph_core::view::instance_pins;

#[test]
fn files_to_generated_code() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/data/order/");
    let args = [format!("{dir}a_uses.sv"), format!("{dir}b_defs.sv"), format!("+incdir+{dir}")];
    let d = Design::new(parse_args(&args_of(&args))).build(None);
    let top = d.module_named("a_top").unwrap();
    let env = d.default_env(top);
    let pins = instance_pins(&d, top, &top.instances[0], &env);
    assert_eq!(pins.iter().map(|p| p.width).collect::<Vec<_>>(), [Some(1), Some(12)]);
    assert_eq!(d.tops().len(), 3);
    let late = d.module_named("late_mod").unwrap();
    let g = Generator::new(&d, late, None);
    assert!(GENERATORS.iter().all(|k| g.generate(k.0).is_some_and(|t| t.contains("late_mod"))));
}
