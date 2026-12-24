//! Loads the same design again and again in one process and checks that memory does not
//! keep growing:
//!
//!     cargo run --release -p rtlgraph-core --example reload -- NAME LOADS sources...
//!
//! Every byte asked for and given back is counted, so a leak of any size shows.  Each
//! round reads and links the design, looks at pins, notes and generated code, and drops
//! it all; every second round has a macro forced off, like switching it in the window.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use rtlgraph_core::design::Design;
use rtlgraph_core::filelist::{args_of, parse_args};
use rtlgraph_core::generate::{Generator, GENERATORS};
use rtlgraph_core::sym;
use rtlgraph_core::view::instance_pins;

struct Counting;
static BYTES: AtomicIsize = AtomicIsize::new(0);
static BLOCKS: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);

fn add(n: isize) {
    PEAK.fetch_max(BYTES.fetch_add(n, Relaxed) + n, Relaxed);
}

// SAFETY: hands everything on to the system allocator unchanged and only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size() as isize);
        BLOCKS.fetch_add(1, Relaxed);
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        add(l.size() as isize);
        BLOCKS.fetch_add(1, Relaxed);
        System.alloc_zeroed(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        BYTES.fetch_sub(l.size() as isize, Relaxed);
        BLOCKS.fetch_sub(1, Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        add(n as isize - l.size() as isize);
        System.realloc(p, l, n)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// What the system says the process uses now, in MB.
#[cfg(windows)]
fn system_mb() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        /// peak and current working set, four pool figures, private memory, its peak
        v: [usize; 8],
    }
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, out: *mut Counters, size: u32) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut c = Counters { cb: size, ..Default::default() };
    // SAFETY: `c` has the layout and size of PROCESS_MEMORY_COUNTERS.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) };
    c.v[6] as f64 / 1e6
}
#[cfg(not(windows))]
fn system_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = s.lines().find_map(|l| l.strip_prefix("RssAnon:")?.trim().strip_suffix(" kB")?.parse::<f64>().ok());
    kb.unwrap_or(0.0) * 1024.0 / 1e6
}

fn round(args: &[String], off: bool) -> usize {
    let mut d = Design::new(parse_args(&args_of(args)));
    if off {
        d.forced.insert("HAS_DEBUG".into(), None);
    }
    let d = d.build(None);
    let mut n = d.warnings.len() + d.tops().len();
    for u in d.units().take(300) {
        let env = d.default_env(u);
        n += u.instances.iter().take(200).map(|i| instance_pins(&d, u, i, &env).len()).sum::<usize>();
        n += d.notes_for(u).len();
        let g = Generator::new(&d, u, None);
        n += GENERATORS.iter().filter_map(|k| g.generate(k.0)).map(|t| t.len()).sum::<usize>();
    }
    n
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (name, loads) = (&a[0], a[1].parse::<usize>().expect("number of loads").max(8));
    // after each load: bytes, blocks, names, MB as the system sees it
    let mut seen = Vec::with_capacity(loads);
    let t = std::time::Instant::now();
    for i in 0..loads {
        assert!(round(&a[2..], i % 2 == 1) > 0, "nothing was read");
        let names = sym::lock().count();
        seen.push((BYTES.load(Relaxed), BLOCKS.load(Relaxed), names, system_mb()));
    }
    let mb = |b: isize| b as f64 / 1e6;
    println!("{name}: {loads} loads in {:.0} s, at most {:.1} MB in use at once", t.elapsed().as_secs_f64(), mb(PEAK.load(Relaxed)));
    println!("  {:>6}  {:>12}  {:>9}  {:>9}  {:>9}", "load", "bytes kept", "blocks", "names", "system MB");
    for k in [1, 2, 3, 10, loads / 4, loads / 2, loads * 3 / 4, loads] {
        let (bytes, blocks, names, sys) = seen[k - 1];
        println!("  {k:>6}  {bytes:>12}  {blocks:>9}  {names:>9}  {sys:>9.1}");
    }
    // both kinds of round are warm by the third load; compare the rest of the run
    let (from, to) = (seen[loads / 4 - 1], seen[loads - 1]);
    let grown = to.0 - from.0;
    println!("  grown since load {}: {grown} bytes, {} blocks, {} names", loads / 4, to.1 - from.1, to.2 - from.2);
    if grown > 0 || to.1 > from.1 || to.2 > from.2 {
        println!("  LEAK in {name}");
        std::process::exit(1);
    }
}
