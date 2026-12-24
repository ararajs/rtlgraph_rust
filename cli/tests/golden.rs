//! The full report on small designs must stay exactly as recorded in tests/golden.  The
//! recordings were made with the Python version (tests/pydump.py); to accept a change,
//! run with RTLGRAPH_BLESS=1.

use std::path::Path;
use std::process::{Command, Output};

fn rtlgraph(args: &[&str]) -> Output {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    Command::new(env!("CARGO_BIN_EXE_rtlgraph")).current_dir(root).arg("--headless").args(args).output().unwrap()
}

/// Text without line-end differences and without the folder of this checkout.
fn tidy(b: &[u8]) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_string_lossy().replace('\\', "/");
    String::from_utf8_lossy(b).replace("\r\n", "\n").replace(&root, "<root>")
}

fn golden(name: &str, args: &[&str]) {
    let o = rtlgraph(&[&["--dump-all", "--warnings"], args].concat());
    assert!(o.status.success());
    // the first line of stderr has the time in it
    let got = tidy(&o.stderr).split_once('\n').unwrap().1.to_string() + &tidy(&o.stdout);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/golden").join(name);
    if std::env::var_os("RTLGRAPH_BLESS").is_some() {
        std::fs::write(&file, &got).unwrap();
        return;
    }
    let want = tidy(&std::fs::read(&file).unwrap());
    if let Some((n, (w, g))) = want.lines().zip(got.lines()).enumerate().find(|(_, (w, g))| w != g) {
        panic!("{name} line {}:\n  recorded: {w}\n  now:      {g}", n + 1);
    }
    assert_eq!(want.lines().count(), got.lines().count(), "{name}: different length");
}

#[test]
fn examples() {
    golden("examples.txt", &["-f", "examples/files.f"]);
}

#[test]
fn examples_with_overrides() {
    golden("forced.txt", &["-f", "examples/files.f", "--force", "SYNTHESIS", "--undef", "HAS_DEBUG"]);
}

#[test]
fn tricky_syntax() {
    golden("tricky.txt", &["tests/data/tricky.sv"]);
}

#[test]
fn package_constants() {
    golden("packages.txt", &["tests/data/packages"]);
}

#[test]
fn any_file_order() {
    golden("order.txt", &["tests/data/order"]);
}

#[test]
fn command_line() {
    let out = |args: &[&str]| tidy(&rtlgraph(args).stdout);
    assert!(out(&["--version"]).starts_with("rtlgraph "));
    assert!(out(&["-f", "examples/files.f", "--tree", "sync_fifo"]).starts_with("sync_fifo\n"));
    assert!(out(&["-f", "examples/files.f"]).starts_with("soc_top\n"));
    assert_eq!(rtlgraph(&["-f", "examples/files.f", "--detail", "nope"]).status.code(), Some(1));
    assert_eq!(rtlgraph(&["--ports"]).status.code(), Some(2));
    let why = out(&["examples", "--why", "examples/rtl/soc_top.sv", "--why", "README.md"]);
    assert!(why.contains("soc_top.sv: read: source file") && why.contains("README.md: not read"), "{why}");
}

#[test]
fn generated_files() {
    let dir = std::env::temp_dir().join(format!("rtlgraph-test-{}", std::process::id()));
    let d = dir.to_string_lossy();
    let o = rtlgraph(&["-f", "examples/files.f", "--gen", "sync_fifo", "--what", "pkg,in_struct2wires", "--out", &d]);
    assert!(o.status.success());
    let text = std::fs::read_to_string(dir.join("sync_fifo_in_struct2wires.sv")).unwrap();
    assert!(text.contains("assign wdata = in_s.wdata;"));
    std::fs::remove_file(dir.join("sync_fifo_in_struct2wires.sv")).unwrap();
    std::fs::remove_file(dir.join("sync_fifo_pkg.sv")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
