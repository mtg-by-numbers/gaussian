//! The dispatch level: a cap never raises it, names round-trip, and the
//! levels a test runs end at the detected one.

gx_alloc::install!();

use gx_simd::{Level, Tier};

#[test]
fn cap_never_raises_and_names_round_trip() {
    let top = Level::detect();
    for t in Tier::ALL {
        let c = top.cap(t);
        assert!(
            c <= top && c.tier() <= t,
            "cap({t:?}) of {top:?} gave {c:?}"
        );
        assert_eq!(Tier::parse(t.name()), Some(t));
        assert_eq!(top.cap_named(t.name()), Ok(c));
        assert_eq!(c.cap(Tier::Avx512Vnni), c, "a cap above the level keeps it");
    }
    assert!(top.cap_named("avx3").is_err());
    assert_eq!(Level::SCALAR.cap(Tier::Avx512Vnni), Level::SCALAR);
    let avail: Vec<Level> = top.available().collect();
    assert_eq!(avail.first(), Some(&Level::SCALAR));
    assert_eq!(avail.last(), Some(&top));
    assert_eq!(avail.len(), top.tier() as usize + 1);
}
