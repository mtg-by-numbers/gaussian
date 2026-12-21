//! Test-only engine break switch (docs/hld/16-scenarios.md, "Engine points";
//! design: `design-mutants-engine-1204.md` section 3B).
//!
//! A one-line wrong branch in gx-state, gx-view or gx-core sits behind
//! `mutant::on("name")`, and a registered gx-scenario mutant turns it on, for
//! one engine call at a time, through [`with`]. Only gx-scenario's
//! `CoreEngine` calls [`with`]; the real engine never does.
//!
//! Live only with debug assertions (owner decision D-MUT1, no Cargo feature).
//! In an optimised build [`on`] is a constant `false` that compiles away, [`with`]
//! just runs `f`, and nothing here names `std`, so production core code stays
//! `no_std` (the `no-std` static step builds with debug assertions off). With
//! debug assertions the switch is a `const`-initialised thread-local that
//! neither allocates nor registers a destructor; it is scoped by [`with`], so
//! parallel tests never see each other's switch. This is the one core file
//! that names `std` (`tools/static/no_alloc.sh` exempts it by path).

/// Whether engine points are compiled in (a debug build).
pub const LIVE: bool = cfg!(debug_assertions);

/// The name a harness turns on for a wrong engine that has no engine point of
/// its own (it breaks the store from outside, between engine calls): no
/// [`on`] site matches it, and [`any`] reads it.
pub const WRONG_ENGINE: &str = "wrong-engine";

/// Whether a wrong engine runs on this thread (any name [`with`] turned on).
/// The real engine's debug-only checks of its callers' contracts stand down
/// there: a wrong engine breaks the store on purpose. Always `false` in an
/// optimised build.
#[inline(always)]
pub fn any() -> bool {
    #[cfg(debug_assertions)]
    {
        live::ON.get().is_some()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

#[cfg(debug_assertions)]
mod live {
    extern crate std;
    std::thread_local! {
        pub(super) static ON: core::cell::Cell<Option<&'static str>> =
            const { core::cell::Cell::new(None) };
    }
}

/// Whether the named engine point is on for this thread (always `false`
/// without debug assertions).
#[inline(always)]
pub fn on(name: &'static str) -> bool {
    #[cfg(debug_assertions)]
    {
        live::ON.get() == Some(name)
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = name;
        false
    }
}

/// Runs `f` with engine point `name` on (`None`: none), restoring the
/// previous value afterwards, also when `f` panics (a drop guard).
#[inline(always)]
pub fn with<R>(name: Option<&'static str>, f: impl FnOnce() -> R) -> R {
    #[cfg(debug_assertions)]
    {
        struct Restore(Option<&'static str>);
        impl Drop for Restore {
            fn drop(&mut self) {
                live::ON.set(self.0);
            }
        }
        let _restore = Restore(live::ON.replace(name));
        f()
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = name;
        f()
    }
}
