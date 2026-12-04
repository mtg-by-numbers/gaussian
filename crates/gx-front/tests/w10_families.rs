//! The lowering families' registry (`gx_front::lower::families`): the checks that
//! hold for every family at once and that no family edits (each family's stubs and
//! refusals are in its own `tests/w10_<family>.rs`). Names are distinct, the
//! lowered-faces cache key carries every family's name and version, and the key
//! follows a version or a kind list.

gx_alloc::install!();

use gx_front::lower::families::{self, ALL, Family};
use gx_front::lower::lanes;

#[test]
fn family_names_are_distinct() {
    for (i, f) in ALL.iter().enumerate() {
        assert!(!f.name.is_empty());
        assert!(
            ALL.iter().skip(i + 1).all(|g| g.name != f.name),
            "{} twice",
            f.name
        );
    }
}

#[test]
fn the_key_covers_every_family() {
    let key = families::key();
    assert_eq!(key, families::key_of(&ALL) + &lanes::key());
    for f in &ALL {
        assert!(key.contains(f.name), "{} missing from the key", f.name);
        assert!(
            key.contains(f.version),
            "{} missing from the key",
            f.version
        );
        assert!(f.kinds.iter().all(|k| families::lowered(k)));
    }
    for l in lanes::ALL.iter().filter(|l| !l.kinds.is_empty()) {
        assert!(key.contains(l.name), "{} missing from the key", l.name);
        assert!(l.kinds.iter().all(|k| families::lowered(k)));
    }
}

#[test]
fn the_key_follows_a_version_and_a_kind_list() {
    const A: &[&str] = &["Kind::A"];
    let one = [
        Family {
            name: "one",
            kinds: A,
            version: "one/0",
        },
        Family {
            name: "two",
            kinds: &[],
            version: "two/0",
        },
    ];
    let mut bumped = one;
    bumped[1].version = "two/1";
    assert_ne!(families::key_of(&one), families::key_of(&bumped));
    let mut more = one;
    more[1].kinds = A;
    assert_ne!(families::key_of(&one), families::key_of(&more));
    assert_eq!(families::key_of(&one), families::key_of(&one));
}
