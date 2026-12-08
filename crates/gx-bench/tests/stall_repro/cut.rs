//! The recorder's cut decision: its answer's index among those it lists.

/// The index of `chosen` in `posed`, or the outcome `Unlisted(..)` (no capacity stall).
pub fn cut_of(posed: &[u32], chosen: u32) -> Result<u16, String> {
    let at = posed.iter().position(|&x| x == chosen);
    at.map(|i| i as u16)
        .ok_or_else(|| format!("Unlisted(listed {}, chosen {chosen:#x})", posed.len()))
}

/// An empty or unlisted cut is its own outcome, never a panic.
#[test]
fn an_unlisted_cut_is_an_outcome() {
    assert_eq!(cut_of(&[7, 9, 11], 9), Ok(1));
    let (a, b) = (cut_of(&[], 0), cut_of(&[7, 9], 8));
    assert_eq!(a.unwrap_err(), "Unlisted(listed 0, chosen 0x0)");
    assert!(b.is_err());
}
