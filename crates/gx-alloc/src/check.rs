//! `gx-alloc::check`: the checking global allocator and the `alloc_scope!` guard.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md), "Algorithms:
//! checking allocator" and "LLD / Data"; module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Scope ids come from `alloc/signoffs.toml`, read at compile time: each
//! `[scope."<id>"]` header is one id, numbered in file order. [`lookup`] runs in
//! a `const`, so `alloc_scope!` with an id not in the file fails to compile:
//!
//! ```compile_fail
//! fn f() {
//!     gx_alloc::alloc_scope!(nope);
//! }
//! ```
//!
//! while a listed id compiles, so the failure above is the id's:
//!
//! ```
//! fn f() {
//!     gx_alloc::alloc_scope!(alloc.test.ring);
//!     gx_alloc::alloc_scope!("alloc.test.ring");
//! }
//! f();
//! ```
//!
//! Checking is per thread and opt-in: [`arm`] starts it and returns a guard
//! whose drop panics if any allocation on that thread had no open scope. The
//! test harness's own threads are never armed, so only the code under test is
//! checked.
//!
//! The backing allocator is `System`, or jemalloc with the `jemalloc` feature
//! (binaries; tests keep `System`). Under jemalloc, a pool's allocations go to
//! the pool's own arena (`pool`), selected by a thread-local arena hint that the
//! pool sets alongside its scope.

#[cfg(not(feature = "jemalloc"))]
use std::alloc::System;
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The sign-off file, as text.
pub const SIGNOFFS: &str = include_str!("../../../alloc/signoffs.toml");

/// Number of signed-off scope ids.
pub const SCOPE_COUNT: usize = count_scopes(SIGNOFFS);

/// A signed-off scope id: its index in `alloc/signoffs.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopeId(u16);

impl ScopeId {
    const NONE: u16 = u16::MAX;

    /// The index of this id in the sign-off file.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

const HEADER: &[u8] = b"[scope.\"";

/// Where the id of a `[scope."<id>"]` header starting at byte `i` ends, if the
/// line at `i` is such a header: `(id_start, id_end)`.
const fn header_at(t: &[u8], mut i: usize) -> Option<(usize, usize)> {
    while i < t.len() && (t[i] == b' ' || t[i] == b'\t') {
        i += 1;
    }
    let mut k = 0;
    while k < HEADER.len() {
        if i + k >= t.len() || t[i + k] != HEADER[k] {
            return None;
        }
        k += 1;
    }
    let start = i + k;
    let mut end = start;
    while end < t.len() && t[end] != b'"' && t[end] != b'\n' {
        end += 1;
    }
    if end + 1 < t.len() && t[end] == b'"' && t[end + 1] == b']' && end > start {
        Some((start, end))
    } else {
        None
    }
}

const fn next_line(t: &[u8], mut i: usize) -> usize {
    while i < t.len() && t[i] != b'\n' {
        i += 1;
    }
    i + 1
}

/// Counts the `[scope."<id>"]` headers in a sign-off text.
pub const fn count_scopes(text: &str) -> usize {
    let t = text.as_bytes();
    let (mut i, mut n) = (0, 0);
    while i < t.len() {
        if header_at(t, i).is_some() {
            n += 1;
        }
        i = next_line(t, i);
    }
    n
}

/// The index of `id` among the headers of a sign-off text, if listed.
pub const fn scope_index(text: &str, id: &str) -> Option<u16> {
    let (t, want) = (text.as_bytes(), id.as_bytes());
    let (mut i, mut n) = (0, 0u16);
    while i < t.len() {
        if let Some((s, e)) = header_at(t, i) {
            if e - s == want.len() {
                let mut k = 0;
                while k < want.len() && t[s + k] == want[k] {
                    k += 1;
                }
                if k == want.len() {
                    return Some(n);
                }
            }
            n += 1;
        }
        i = next_line(t, i);
    }
    None
}

/// The scope id for `id`; panics (a compile error in a `const`) if the id is
/// not in `alloc/signoffs.toml`.
pub const fn lookup(id: &str) -> ScopeId {
    match scope_index(SIGNOFFS, id) {
        Some(n) => ScopeId(n),
        None => panic!("alloc_scope!: scope id is not signed off in alloc/signoffs.toml"),
    }
}

/// Opens a signed-off allocation scope until the end of the enclosing block.
///
/// `alloc_scope!(search.fork);` or `alloc_scope!("search.fork");`. The id is
/// checked against `alloc/signoffs.toml` at compile time.
#[macro_export]
macro_rules! alloc_scope {
    ($id:literal) => {
        let _gx_alloc_scope = $crate::check::Scope::enter({
            const ID: $crate::check::ScopeId = $crate::check::lookup($id);
            ID
        });
    };
    ($first:ident $(. $rest:ident)*) => {
        let _gx_alloc_scope = $crate::check::Scope::enter({
            const ID: $crate::check::ScopeId =
                $crate::check::lookup(concat!(stringify!($first) $(, ".", stringify!($rest))*));
            ID
        });
    };
}

/// `alone!();`, a test's first line: [`alone`], returning from the test in the parent process.
#[macro_export]
macro_rules! alone {
    () => {
        if !$crate::check::alone() {
            return;
        }
    };
}

/// Installs [`Checking`] as the binary's global allocator.
///
/// `install!(root)` installs it, once per binary: in a binary's crate root, and in the root of
/// every crate's integration-test binary (`tests/main.rs` under Cargo, `tools/build/bundle_root.rs`
/// under Bazel; `gx_tests`, tools/build/tests.bzl). Each `tests/*.rs` file is a module of that
/// binary and starts with `install!()`, which declares nothing: it marks the file as a test of the
/// checking allocator (`tests/install.rs`), whose root installed it.
#[macro_export]
macro_rules! install {
    () => {};
    (root) => {
        #[global_allocator]
        static GX_ALLOC_CHECK: $crate::check::Checking = $crate::check::Checking;
    };
}

thread_local! {
    static TOP: Cell<u16> = const { Cell::new(ScopeId::NONE) };
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static UNSCOPED: Cell<u32> = const { Cell::new(0) };
    static FIRST_UNSCOPED_SIZE: Cell<usize> = const { Cell::new(0) };
    static ARENA: Cell<u32> = const { Cell::new(NO_ARENA) };
}

/// No arena hint: the backing allocator's default arena.
pub(crate) const NO_ARENA: u32 = u32::MAX;

/// Sets this thread's arena hint; returns the previous one. Only `pool` calls
/// it, inside a pool's scope; `System` ignores it.
pub(crate) fn set_arena(a: u32) -> u32 {
    ARENA.try_with(|c| c.replace(a)).unwrap_or(NO_ARENA)
}

#[cfg_attr(not(feature = "jemalloc"), allow(dead_code))]
#[inline]
fn arena() -> u32 {
    ARENA.try_with(Cell::get).unwrap_or(NO_ARENA)
}

static FAILED: AtomicBool = AtomicBool::new(false);
static ABORT: AtomicBool = AtomicBool::new(false);

/// Per-scope counters: allocations and bytes, one fixed cell per scope id.
static ALLOCS: [AtomicU64; SCOPE_COUNT] = [const { AtomicU64::new(0) }; SCOPE_COUNT];
static BYTES: [AtomicU64; SCOPE_COUNT] = [const { AtomicU64::new(0) }; SCOPE_COUNT];

/// Set in the child process [`alone`] starts.
const ALONE: &str = "GX_TEST_ALONE";

/// Runs the calling `#[test]` alone, in a child process of its own test binary, and says
/// whether the caller is that child. A crate's test files share one binary (`tests/main.rs`),
/// so a test that reads a process-wide count (the checking allocator's, a view's probes) would
/// see another file's tests moving it; the child runs only this test (`--exact`, one thread).
/// Call it first, as `gx_alloc::alone!();`. In the parent it returns `false`
/// once the child passed and panics with the child's output when it failed.
pub fn alone() -> bool {
    if std::env::var_os(ALONE).is_some() {
        return true;
    }
    let me = std::thread::current();
    let name = me.name().expect("alone: call it from a #[test]");
    let exe = std::env::current_exe().expect("alone: the test binary's path");
    let out = std::process::Command::new(exe)
        .args([
            "--exact",
            name,
            "--include-ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(ALONE, "1")
        .output()
        .expect("alone: run the test binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    print!("{stdout}");
    eprint!("{stderr}");
    assert!(
        out.status.success() && stdout.contains("test result: ok. 1 passed"),
        "alone: {name} failed in its own process ({})",
        out.status
    );
    false
}

/// True once any armed thread made an unscoped allocation.
pub fn failed() -> bool {
    FAILED.load(Ordering::Relaxed)
}

/// Abort the process at the first unscoped allocation instead of recording it.
pub fn set_abort(on: bool) {
    ABORT.store(on, Ordering::Relaxed);
}

/// Allocations and bytes counted in a scope so far.
pub fn counters(id: ScopeId) -> (u64, u64) {
    (
        ALLOCS[id.index()].load(Ordering::Relaxed),
        BYTES[id.index()].load(Ordering::Relaxed),
    )
}

/// An open scope; restores the enclosing scope on drop.
#[must_use = "a scope closes when dropped"]
pub struct Scope {
    prev: u16,
}

impl Scope {
    /// Opens `id` on this thread.
    pub fn enter(id: ScopeId) -> Scope {
        let prev = TOP.with(|t| t.replace(id.0));
        Scope { prev }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        TOP.with(|t| t.set(self.prev));
    }
}

/// Checking on this thread; see [`arm`].
#[must_use = "checking stops when the guard is dropped"]
pub struct Armed {
    /// Whether an enclosing guard was armed.
    outer: bool,
    /// The enclosing guard's unscoped count when this one armed.
    outer_unscoped: u32,
    _not_send: core::marker::PhantomData<*const ()>,
}

/// Starts checking this thread: unscoped allocations are counted until the
/// guard drops, and the drop panics if there were any. Guards nest: an inner
/// guard counts from zero, and when it ends the outer guard is still armed
/// and its count includes the inner one's.
pub fn arm() -> Armed {
    let outer_unscoped = UNSCOPED.with(|u| u.replace(0));
    let outer = ARMED.with(|a| a.replace(true));
    Armed {
        outer,
        outer_unscoped,
        _not_send: core::marker::PhantomData,
    }
}

impl Armed {
    /// Unscoped allocations on this thread since [`arm`].
    pub fn unscoped(&self) -> u32 {
        UNSCOPED.with(Cell::get)
    }

    /// Stops checking without failing; returns the unscoped count.
    pub fn disarm(self) -> u32 {
        let n = self.end();
        core::mem::forget(self);
        n
    }

    /// Hands checking back to the enclosing guard (or stops it); returns
    /// this guard's unscoped count.
    fn end(&self) -> u32 {
        let n = UNSCOPED.with(Cell::get);
        ARMED.with(|a| a.set(self.outer));
        UNSCOPED.with(|u| u.set(self.outer_unscoped.saturating_add(n)));
        n
    }
}

impl Drop for Armed {
    fn drop(&mut self) {
        let n = self.end();
        if n > 0 && !std::thread::panicking() {
            let size = FIRST_UNSCOPED_SIZE.with(Cell::get);
            panic!(
                "gx-alloc: {n} allocation(s) outside a signed-off alloc_scope! \
                 (first: {size} bytes); sign one off in alloc/signoffs.toml"
            );
        }
    }
}

/// The checking global allocator: forwards to the backing allocator (`System`,
/// or jemalloc with the `jemalloc` feature), counting per scope and recording
/// any allocation made on an armed thread with no open scope.
pub struct Checking;

impl Checking {
    #[inline]
    fn note(size: usize) {
        let top = TOP.try_with(Cell::get).unwrap_or(ScopeId::NONE);
        if top != ScopeId::NONE {
            let s = top as usize;
            ALLOCS[s].fetch_add(1, Ordering::Relaxed);
            BYTES[s].fetch_add(size as u64, Ordering::Relaxed);
            return;
        }
        if !ARMED.try_with(Cell::get).unwrap_or(false) {
            return;
        }
        if ABORT.load(Ordering::Relaxed) {
            std::process::abort();
        }
        FAILED.store(true, Ordering::Relaxed);
        let _ = UNSCOPED.try_with(|u| {
            if u.get() == 0 {
                let _ = FIRST_UNSCOPED_SIZE.try_with(|f| f.set(size));
            }
            u.set(u.get() + 1);
        });
    }
}

#[cfg(not(feature = "jemalloc"))]
#[allow(unsafe_code)]
// SAFETY: every call forwards to `System` with the caller's arguments; the
// bookkeeping touches only atomics and const-initialised thread-locals, which
// never allocate.
unsafe impl GlobalAlloc for Checking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::note(new_size);
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `GlobalAlloc::dealloc`'s contract.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[cfg(feature = "jemalloc")]
#[allow(unsafe_code)]
// SAFETY: every call forwards to jemalloc's mallocx, rallocx or sdallocx with
// the caller's size and flags derived from the caller's layout (the same flags
// for a block's allocation and its free, as sdallocx requires); the bookkeeping
// touches only atomics and const-initialised thread-locals, which never allocate.
unsafe impl GlobalAlloc for Checking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        let f = crate::je::flags(layout.align(), layout.size(), arena());
        // SAFETY: `GlobalAlloc::alloc` callers pass a non-zero size, which
        // mallocx requires.
        unsafe { crate::je::mallocx(layout.size(), f).cast() }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::note(layout.size());
        let f = crate::je::flags(layout.align(), layout.size(), arena()) | crate::je::ZERO;
        // SAFETY: as for `alloc`.
        unsafe { crate::je::mallocx(layout.size(), f).cast() }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::note(new_size);
        let f = crate::je::flags(layout.align(), new_size, arena());
        // SAFETY: `ptr` came from this allocator with `layout`, and
        // `new_size` is non-zero (`GlobalAlloc::realloc`'s contract).
        unsafe { crate::je::rallocx(ptr.cast(), new_size, f).cast() }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let f = crate::je::flags(layout.align(), layout.size(), arena());
        // SAFETY: `ptr` came from this allocator with `layout`
        // (`GlobalAlloc::dealloc`'s contract).
        unsafe { crate::je::sdallocx(ptr.cast(), layout.size(), f) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# c\n[scope.\"search.fork\"]\ncrate = \"gx-search\"\n  [scope.\"log.ring\"]\n[scope.\"\"]\n[scope.\"bad\"\n";

    #[test]
    fn parses_headers_in_order() {
        assert_eq!(count_scopes(SAMPLE), 2);
        assert_eq!(scope_index(SAMPLE, "search.fork"), Some(0));
        assert_eq!(scope_index(SAMPLE, "log.ring"), Some(1));
        assert_eq!(scope_index(SAMPLE, "search"), None);
        assert_eq!(scope_index(SAMPLE, "bad"), None);
    }

    /// The value of `key = "..."` in one sign-off table.
    fn field<'a>(table: &'a str, key: &str) -> Option<&'a str> {
        table.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches('"'))
        })
    }

    #[test]
    fn every_signoff_has_its_fields() {
        let kinds: Vec<&str> = crate::pool::Kind::ALL.iter().map(|k| k.name()).collect();
        let tables: Vec<&str> = SIGNOFFS.split("\n[scope.").skip(1).collect();
        assert_eq!(tables.len(), SCOPE_COUNT);
        for t in tables {
            let id = t.split('"').nth(1).unwrap();
            for key in ["crate", "owner", "pool", "reason"] {
                assert!(
                    field(t, key).is_some_and(|v| !v.is_empty()),
                    "{id}: no {key}"
                );
            }
            for key in ["max_allocs_per_transition", "max_bytes_per_transition"] {
                let v = field(t, key).unwrap_or_else(|| panic!("{id}: no {key}"));
                assert!(v.parse::<u32>().is_ok(), "{id}: {key} is not a u32");
            }
            let pool = field(t, "pool").unwrap();
            assert!(
                pool == "default" || kinds.contains(&pool),
                "{id}: pool {pool}"
            );
        }
    }

    #[test]
    fn signoff_ids_are_unique() {
        let t = SIGNOFFS.as_bytes();
        let mut i = 0;
        let mut n = 0u16;
        while i < t.len() {
            if let Some((s, e)) = header_at(t, i) {
                let id = core::str::from_utf8(&t[s..e]).unwrap();
                assert_eq!(
                    scope_index(SIGNOFFS, id),
                    Some(n),
                    "duplicate scope id {id}"
                );
                n += 1;
            }
            i = next_line(t, i);
        }
    }
}
