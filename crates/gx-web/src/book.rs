//! `gx-web::book`: a table's program, either the process's Commander
//! program (the pre-made table) or one linked for the table alone
//! ([`crate::pool::Pool::link`]), behind one type so every table of the
//! server is the same `Table<Book>`.
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Tables".

use gx_server::real::RealBook;
use gx_view::ce::part::{Face, Part, Program, Static};

/// A table's program.
pub enum Book {
    /// The process's Commander program, shared by the tables that use it.
    Shared(&'static RealBook),
    /// A program linked for one table, dropped with it.
    Own(Box<RealBook>),
}

impl Book {
    fn p(&self) -> &RealBook {
        match self {
            Self::Shared(b) => b,
            Self::Own(b) => b,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        self.p().face(card, face)
    }
    fn face_down(&self, profile: u8) -> Face {
        self.p().face_down(profile)
    }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        self.p().subtypes(card, face)
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.p().statics(card, face)
    }
    fn layout(&self, card: u16) -> u8 {
        self.p().layout(card)
    }
    fn has_faces(&self) -> bool {
        self.p().has_faces()
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        self.p().part(routine, part)
    }
    fn spell(&self, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
        self.p().spell(card, face)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        self.p().spell_by_routine(routine)
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        self.p().ability(card, face, i)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.p().ability_by_routine(routine)
    }
    fn has_triggers(&self) -> bool {
        self.p().has_triggers()
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
        self.p().trigger(card, face, i)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
        self.p().trigger_by_routine(routine)
    }
}
