//! `Program::features()` (#447): the program-wide facts of faces, triggers and
//! flexible mana read as one [`Features`] value. A program that states nothing
//! has none; a program that sets `features()` answers it through every wrapper.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, NoProgram, Program};

/// States nothing: `features()` is the trait's default body.
struct Silent;

impl Program for Silent {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

/// Sets `features()` alone.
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
fn a_silent_program_has_no_features() {
    assert_eq!(Silent.features(), Features::NONE);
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
