//! A triggered ability's once-each-turn limit shared by the events of one printed ability (CR 603.2h).
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme).

macro_rules! items {
    () => {
        /// Whether triggered ability `routine`'s "only once each turn" limit is
        /// the one of the routine before it: two events of one printed ability
        /// share one limit (CR 603.2h). False by default.
        fn once_with_prev(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
    };
}
pub(in crate::ce::part) use items;
