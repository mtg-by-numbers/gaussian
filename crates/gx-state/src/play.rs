//! The play layout: the one layout the crates outside the core name (D30).
//!
//! Design: [00-overview](../../../docs/hld/00-overview.md#module-map). By default
//! [`store`], [`fork`] and [`scratch`] are the four-seat modules of the same names
//! (`n4`); with the Cargo feature `two-seat` they are the two-seat ones (`n2`).
//! An alias only: no item is defined here.

#[cfg(feature = "two-seat")]
pub use crate::fork::n2 as fork;
#[cfg(not(feature = "two-seat"))]
pub use crate::fork::n4 as fork;
#[cfg(feature = "two-seat")]
pub use crate::scratch::n2 as scratch;
#[cfg(not(feature = "two-seat"))]
pub use crate::scratch::n4 as scratch;
#[cfg(feature = "two-seat")]
pub use crate::store::n2 as store;
#[cfg(not(feature = "two-seat"))]
pub use crate::store::n4 as store;

/// Seat count of the play layout: 4 by default, 2 under `two-seat`.
pub const N: usize = store::N;

#[cfg(test)]
mod tests {
    /// The default build plays four seats; `two-seat` plays two.
    #[test]
    fn n_is_four_by_default() {
        #[cfg(not(feature = "two-seat"))]
        assert_eq!(super::N, 4);
        #[cfg(feature = "two-seat")]
        assert_eq!(super::N, 2);
        assert_eq!(super::store::N, super::N);
    }
}
