//! `gx-alloc::je`: the jemalloc calls behind the `jemalloc` feature: the
//! allocation flags, and explicit arenas through `mallctl`.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md), "Allocator in
//! binaries" (explicit arenas through `mallctl`) and "Pools". Private to the crate:
//! `check` allocates through it and `pool` owns one arena per pool.

use core::ffi::{c_int, c_void};
use tikv_jemalloc_sys as sys;

pub(crate) use sys::{mallocx, rallocx, sdallocx};

/// `MALLOCX_ZERO`.
pub(crate) const ZERO: c_int = sys::MALLOCX_ZERO;

/// The smallest alignment every jemalloc size class already has.
const MIN_ALIGN: usize = 16;

/// The flags for a block of `size` bytes aligned to `align`, in `arena`
/// (`check::NO_ARENA` for the default one). An explicit arena skips the thread
/// cache, so its byte count is exact and its blocks never sit in a cache that
/// outlives the arena.
#[inline]
pub(crate) fn flags(align: usize, size: usize, arena: u32) -> c_int {
    let mut f = 0;
    if align > MIN_ALIGN || align > size {
        f |= sys::MALLOCX_LG_ALIGN(align.trailing_zeros() as usize);
    }
    if arena != crate::check::NO_ARENA {
        f |= sys::MALLOCX_ARENA(arena as usize) | sys::MALLOCX_TCACHE_NONE;
    }
    f
}

/// A NUL-terminated mallctl name `<head><n><tail>`, built without allocating.
struct Name {
    buf: [u8; 64],
}

impl Name {
    fn new(head: &[u8], n: u32, tail: &[u8]) -> Name {
        let mut buf = [0u8; 64];
        let mut len = 0;
        for &b in head {
            buf[len] = b;
            len += 1;
        }
        let mut digits = [0u8; 10];
        let (mut d, mut v) = (0, n);
        loop {
            digits[d] = b'0' + (v % 10) as u8;
            d += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        while d > 0 {
            d -= 1;
            buf[len] = digits[d];
            len += 1;
        }
        for &b in tail {
            buf[len] = b;
            len += 1;
        }
        Name { buf }
    }
}

/// Reads a mallctl value of type `T`; `None` if jemalloc refuses.
fn read<T: Copy + Default>(name: &[u8]) -> Option<T> {
    debug_assert_eq!(name.last(), Some(&0));
    let mut v = T::default();
    let mut len = core::mem::size_of::<T>();
    // SAFETY: `name` is NUL-terminated; `v` is a writable `T` and `len` its size,
    // which is the type jemalloc documents for every name read here.
    let rc = unsafe {
        sys::mallctl(
            name.as_ptr().cast(),
            (&raw mut v).cast::<c_void>(),
            &raw mut len,
            core::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && len == core::mem::size_of::<T>()).then_some(v)
}

/// Runs a mallctl name that takes no value (such as `arena.<i>.destroy`).
fn call(name: &[u8]) -> bool {
    debug_assert_eq!(name.last(), Some(&0));
    // SAFETY: `name` is NUL-terminated; no old or new value is passed.
    let rc = unsafe {
        sys::mallctl(
            name.as_ptr().cast(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            0,
        )
    };
    rc == 0
}

/// A new explicit arena's index (`arenas.create`).
pub(crate) fn arena_create() -> u32 {
    read::<u32>(b"arenas.create\0").expect("gx-alloc: jemalloc arenas.create failed")
}

/// Destroys an arena and recycles its index (`arena.<i>.destroy`). The pool
/// has freed every block first.
pub(crate) fn arena_destroy(i: u32) {
    let ok = call(&Name::new(b"arena.", i, b".destroy\0").buf);
    debug_assert!(ok, "gx-alloc: jemalloc arena.{i}.destroy failed");
}

/// Bytes allocated in arena `i` now: small plus large (`stats.arenas.<i>.*`),
/// after an `epoch` refresh.
pub(crate) fn arena_allocated(i: u32) -> u64 {
    let mut e: u64 = 1;
    // SAFETY: `epoch` takes a u64; `e` is a valid u64 and its size is passed.
    unsafe {
        sys::mallctl(
            c"epoch".as_ptr(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            (&raw mut e).cast::<c_void>(),
            core::mem::size_of::<u64>(),
        );
    }
    let small = read::<usize>(&Name::new(b"stats.arenas.", i, b".small.allocated\0").buf);
    let large = read::<usize>(&Name::new(b"stats.arenas.", i, b".large.allocated\0").buf);
    (small.unwrap_or(0) + large.unwrap_or(0)) as u64
}
