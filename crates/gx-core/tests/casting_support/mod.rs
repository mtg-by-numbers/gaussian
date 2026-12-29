//! A sorcery that does nothing, with one line about its cost, compiled whole: its own routine counts the
//! number beside the record (CR 601.2f).

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting as Rule;
use gx_ir::effect::Body;
use gx_ir::filter::CardType;
use gx_prog::casting::Casting;
use gx_prog::side::{self, CAST_PARTS, CastExtra};
use gx_prog::spell::{Pips, Spell, Timing};

/// `Program::side_flags` of a book with such a card.
pub const FLAGS: u32 = side::flag(side::CAST_EXTRA);

pub struct Priced {
    row: Row,
    extra: Option<CastExtra>,
}

impl Priced {
    pub fn new(rule: Rule) -> Self {
        let card = Card {
            types: vec![CardType::Sorcery],
            abilities: vec![
                Ability::Casting(Box::new(rule)),
                Ability::Spell(Body::default()),
            ],
            ..Card::default()
        };
        let row = compile(&card, &Subtypes::default()).expect("compiles");
        assert_eq!(row.casting.records.len(), 1);
        let extra = row.casting.reads.first().map(|&n| CastExtra {
            number: Some(n),
            parts: [None; CAST_PARTS],
        });
        Self { row, extra }
    }

    pub fn spell(&self, cost: Pips, routine: u16) -> Spell<'_> {
        Spell {
            cost,
            timing: Timing::Sorcery,
            ops: &self.row.ops,
            consts: &self.row.words,
            regs: self.row.regs,
            routine,
            ..Spell::EMPTY
        }
    }

    pub fn records(&self) -> &[Casting] {
        &self.row.casting.records
    }

    /// `Program::cast_extra` of the card.
    pub fn extra(&self, record: u8) -> Option<&CastExtra> {
        self.extra.as_ref().filter(|_| record == 0)
    }
}
