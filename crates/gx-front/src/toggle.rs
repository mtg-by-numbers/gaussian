//! Test-only wrong-compile switches (docs/hld/16-scenarios.md, "Oracle faces"):
//! a one-line wrong branch in the lowering sits behind `toggle::on("name")`, and
//! a scenario mutant turns it on for the oracle build of its card table only.
//!
//! Live only in debug builds or with the `toggles` feature; in a release
//! build [`on`] is a constant `false`, so no wrong branch can ship. The switch
//! is thread-local and scoped by [`with`], so a run is deterministic and
//! parallel tests never see each other's switch.

#[cfg(any(debug_assertions, feature = "toggles"))]
thread_local! {
    static ON: core::cell::Cell<Option<&'static str>> = const { core::cell::Cell::new(None) };
}

/// Whether the named wrong compile is on for this thread.
#[inline]
pub fn on(name: &'static str) -> bool {
    #[cfg(any(debug_assertions, feature = "toggles"))]
    {
        ON.get() == Some(name)
    }
    #[cfg(not(any(debug_assertions, feature = "toggles")))]
    {
        let _ = name;
        false
    }
}

/// Runs `f` with `name` on (`None`: none), restoring the previous value after
/// (also on panic: a drop guard).
pub fn with<R>(name: Option<&'static str>, f: impl FnOnce() -> R) -> R {
    #[cfg(any(debug_assertions, feature = "toggles"))]
    {
        struct Restore(Option<&'static str>);
        impl Drop for Restore {
            fn drop(&mut self) {
                ON.set(self.0);
            }
        }
        let _restore = Restore(ON.replace(name));
        f()
    }
    #[cfg(not(any(debug_assertions, feature = "toggles")))]
    {
        let _ = name;
        f()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_is_scoped() {
        assert!(!on("x"));
        assert!(with(Some("x"), || on("x")));
        assert!(!with(Some("x"), || on("y")));
        assert!(!on("x"));
        let r = std::panic::catch_unwind(|| with(Some("x"), || panic!("boom")));
        assert!(r.is_err());
        assert!(!on("x"));
    }
}
