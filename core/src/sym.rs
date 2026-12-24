//! String interning.  Every name, operator and piece of expression text is stored once
//! and referred to by a 4-byte `Sym`.  Reading a `Sym` is lock-free and works from any
//! thread; adding strings needs the (locked) `Interner`.

use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Sym(pub u32);

/// "not given" (Python's None); reads as an empty string.
pub const NONE: Sym = Sym((1 << 29) - 1);

const FIRST_BITS: u32 = 12;
const NSEG: usize = 20;
#[allow(clippy::declare_interior_mutable_const)]
const NULL: AtomicPtr<&'static str> = AtomicPtr::new(std::ptr::null_mut());
static SEGS: [AtomicPtr<&'static str>; NSEG] = [NULL; NSEG];

/// Segment k holds 2^(FIRST_BITS+k) entries.
#[inline]
fn locate(i: u32) -> (usize, usize) {
    let x = i + (1 << FIRST_BITS);
    let top = 31 - x.leading_zeros();
    ((top - FIRST_BITS) as usize, (x - (1 << top)) as usize)
}

impl Sym {
    #[inline]
    pub fn str(self) -> &'static str {
        if self == NONE {
            return "";
        }
        let (seg, off) = locate(self.0);
        let p = SEGS[seg].load(Ordering::Acquire);
        // SAFETY: a Sym is only handed out after its slot was written, and slots are
        // never changed or freed afterwards.
        unsafe { *p.add(off) }
    }
    #[inline]
    pub fn is_empty(self) -> bool {
        self.0 == 0 || self == NONE
    }
    #[inline]
    pub fn is_none(self) -> bool {
        self == NONE
    }
}

impl std::fmt::Display for Sym {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.str())
    }
}
impl std::fmt::Debug for Sym {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.str())
    }
}

pub struct Interner {
    table: Vec<(u32, u32)>, // (hash, index + 1); 0 = free
    mask: usize,
    len: u32,
    arena: &'static mut [u8],
}

#[inline]
fn hash(b: &[u8]) -> u32 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut h: u64 = b.len() as u64;
    let mut c = b.chunks_exact(8);
    for w in &mut c {
        let v = u64::from_le_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]);
        h = (h ^ v).wrapping_mul(K);
        h ^= h >> 29;
    }
    let mut last: u64 = 0;
    for &x in c.remainder() {
        last = last << 8 | x as u64;
    }
    h = (h ^ last).wrapping_mul(K);
    (h ^ (h >> 32)) as u32
}

impl Interner {
    fn new() -> Self {
        let mut it = Interner { table: vec![(0, 0); 1 << 14], mask: (1 << 14) - 1, len: 0, arena: &mut [] };
        for (i, s) in crate::kw::STRS.iter().enumerate() {
            let got = it.intern(s);
            assert!(got.0 as usize == i, "duplicate built-in string {s:?}");
        }
        it
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        let h = hash(s.as_bytes());
        let mut i = h as usize & self.mask;
        loop {
            let (eh, e) = self.table[i];
            if e == 0 {
                break;
            }
            if eh == h && Sym(e - 1).str() == s {
                return Sym(e - 1);
            }
            i = (i + 1) & self.mask;
        }
        let idx = self.len;
        assert!(idx < NONE.0 - 1, "too many different names");
        let stored = self.store(s);
        let (seg, off) = locate(idx);
        let mut p = SEGS[seg].load(Ordering::Acquire);
        if p.is_null() {
            let v: Vec<&'static str> = vec![""; 1usize << (FIRST_BITS as usize + seg)];
            p = Box::leak(v.into_boxed_slice()).as_mut_ptr();
            SEGS[seg].store(p, Ordering::Release);
        }
        // SAFETY: slot `off` is inside the segment and nobody has this index yet; there
        // is one Interner, behind a mutex.
        unsafe { *p.add(off) = stored };
        self.len += 1;
        self.table[i] = (h, idx + 1);
        if self.len as usize * 2 > self.table.len() {
            self.grow();
        }
        Sym(idx)
    }

    fn store(&mut self, s: &str) -> &'static str {
        if s.is_empty() {
            return "";
        }
        if s.len() > self.arena.len() {
            if s.len() > 4096 {
                return Box::leak(s.to_owned().into_boxed_str());
            }
            self.arena = Box::leak(vec![0u8; 1 << 18].into_boxed_slice());
        }
        let a = std::mem::take(&mut self.arena);
        let (x, rest) = a.split_at_mut(s.len());
        self.arena = rest;
        x.copy_from_slice(s.as_bytes());
        // SAFETY: copied from a str.
        unsafe { std::str::from_utf8_unchecked(x) }
    }

    fn grow(&mut self) {
        let n = self.table.len() * 2;
        let mask = n - 1;
        let mut t = vec![(0u32, 0u32); n];
        for &(h, e) in &self.table {
            if e != 0 {
                let mut i = h as usize & mask;
                while t[i].1 != 0 {
                    i = (i + 1) & mask;
                }
                t[i] = (h, e);
            }
        }
        self.table = t;
        self.mask = mask;
    }
}

static INTERNER: OnceLock<Mutex<Interner>> = OnceLock::new();

/// Lock the interner.  Held for a whole build; nothing else may intern meanwhile.
pub fn lock() -> MutexGuard<'static, Interner> {
    INTERNER.get_or_init(|| Mutex::new(Interner::new())).lock().unwrap_or_else(|e| e.into_inner())
}
