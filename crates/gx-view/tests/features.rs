//! `Program::features()` (#447): the program-wide flags `has_faces`,
//! `has_triggers` and `has_flex_mana` read as one [`Features`] value.
//! A program that keeps only the old flags still answers it; a program that
//! sets `features()` alone answers it through every wrapper.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, NoProgram, Program};

/// Keeps the old flags only: `features()` is the trait's default body.
struct OldFlags {
    faces: bool,
    triggers: bool,
    flex: bool,
}

impl Program for OldFlags {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn has_faces(&self) -> bool {
        self.faces
    }
    fn has_triggers(&self) -> bool {
        self.triggers
    }
    fn has_flex_mana(&self) -> bool {
        self.flex
    }
}

/// Sets `features()` alone: the old flags stay at their defaults.
struct NewOnly(Features);

impl Program for NewOnly {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn features(&self) -> Features {
        self.0
    }
}

struct Wrap(NewOnly);

impl Program for Wrap {
    gx_view::forward_program!(self => &self.0);
}

const ALL: Features = Features {
    faces: true,
    triggers: true,
    flex_mana: true,
};

#[test]
fn default_features_read_the_old_flags() {
    for bits in 0u8..8 {
        let p = OldFlags {
            faces: bits & 1 != 0,
            triggers: bits & 2 != 0,
            flex: bits & 4 != 0,
        };
        let f = p.features();
        assert_eq!(f.faces, p.faces);
        assert_eq!(f.triggers, p.triggers);
        assert_eq!(f.flex_mana, p.flex);
    }
}

#[test]
fn no_program_has_no_features() {
    assert_eq!(NoProgram.features(), Features::default());
    assert_eq!(Features::default(), Features::NONE);
}

#[test]
fn features_forward_through_wrappers() {
    let inner = NewOnly(ALL);
    assert_eq!(inner.features(), ALL);
    let borrowed: &NewOnly = &inner;
    assert_eq!(borrowed.features(), ALL);
    assert_eq!(Wrap(NewOnly(ALL)).features(), ALL);
    let some = Features {
        flex_mana: true,
        ..Features::NONE
    };
    assert_eq!(Wrap(NewOnly(some)).features(), some);
}
