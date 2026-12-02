//! `Program::choosable_names` defaults and forwarding (CR 201.4, 709.4a).

gx_alloc::install!();

use gx_view::ce::part::{Face, NoProgram, Program};

struct Minimal;

impl Program for Minimal {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

struct WithNames(&'static [u32]);

impl Program for WithNames {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn choosable_names(&self) -> &[u32] {
        self.0
    }
}

struct Wrap<P>(P);

impl<P: Program> Program for Wrap<P> {
    gx_view::forward_program!(self => &self.0);
}

#[test]
fn default_program_offers_no_names() {
    let m = Minimal;
    let r: &dyn Program = &m;
    assert!(m.choosable_names().is_empty());
    assert!(r.choosable_names().is_empty());
    assert!(NoProgram.choosable_names().is_empty());
}

#[test]
fn overridden_program_returns_choosable_names() {
    const NAMES: &[u32] = &[2, 5, 9];
    let p = WithNames(NAMES);
    let borrowed: &WithNames = &p;
    let wrapped = Wrap(WithNames(NAMES));
    assert_eq!(p.choosable_names(), NAMES);
    assert_eq!(borrowed.choosable_names(), NAMES);
    assert_eq!(wrapped.choosable_names(), NAMES);
}
