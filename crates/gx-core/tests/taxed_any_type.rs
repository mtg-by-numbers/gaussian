//! A target that makes a hybrid spell cost more, for a player who may spend mana as though it
//! were of any type (CR 609.4b, 601.2b, 601.2f, 601.2h; #7049). Invented cards only: no card that
//! gives such a permission for a spell with a target compiles today.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::costmod::{self, CostMod};
use gx_prog::filter::Filter;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::player_rule::{PlayerRule, kind};
use gx_prog::spell::{Ability, FlexPip, Spell, Target, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, zone_bit};

const FILL: u16 = 1;
/// A land: "{T}: add {R}".
const PEAK: u16 = 2;
/// A creature: a spell costs {1} more for each creature it targets.
const TAXER: u16 = 3;
/// An enchantment: "You may spend mana as though it were mana of any type to cast spells".
const LENS: u16 = 4;
/// A sorcery that costs one hybrid symbol of two colours, neither red, with a target creature.
const CURSE: u16 = 5;

const TAX: [CostMod; 1] = [CostMod {
    flags: costmod::flag::YOU | costmod::flag::INCREASE | costmod::flag::TARGETING,
    pips: [0, 0, 0, 0, 0, 0, 0, 1],
    ..CostMod::NONE
}];
const A_CREATURE: [Target; 1] = [Target::plain(zone_bit::BATTLEFIELD, ty::CREATURE, false)];
const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];
const HYBRID: [FlexPip; 1] = [FlexPip::hybrid(2, 4)];
const ANY_TYPE: [PlayerRule; 1] = [PlayerRule {
    kind: kind::SPEND_ANY_TYPE,
    n: 0,
    filter: Filter::ANY,
}];

struct Book([Op; 2]);

#[rustfmt::skip]
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c {
            PEAK => ty::LAND,
            TAXER => ty::CREATURE,
            LENS => ty::ENCHANTMENT,
            CURSE => ty::SORCERY,
            _ => 0,
        };
        Face { types, power: 1, toughness: 1, name: u32::from(c), ..Face::default() }
    }
    fn has_cost_mods(&self) -> bool { true }
    fn cost_mods(&self, c: u16, _: u8) -> &[CostMod] { if c == TAXER { &TAX } else { &[] } }
    fn has_flex_pips(&self) -> bool { true }
    fn flex_pips(&self, c: u16, _: u8) -> &[FlexPip] { if c == CURSE { &HYBRID } else { &[] } }
    fn has_player_rules(&self) -> bool { true }
    fn has_play_permits(&self) -> bool { true }
    fn player_rules(&self, c: u16, _: u8) -> &[PlayerRule] { if c == LENS { &ANY_TYPE } else { &[] } }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == CURSE).then(|| Spell { targets: &A_CREATURE, ops: &self.0[1..], regs: 1, routine: c, ..Spell::EMPTY })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> { self.spell(r, 0) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> { self.ability(r.checked_sub(100)?, 0, 0) }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        if (c, i) != (PEAK, 0) {
            return None;
        }
        let mut a = Ability { tap: true, mana: mana_bit(false, true, false, false), ..Ability::default() };
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, &RED, 100 + c);
        Some(a)
    }
}

type St = n4::Store;

/// Whether seat 0's first main phase lists the cast of [`CURSE`] with `bf` on its battlefield.
fn listed(bf: &[u16]) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let (book, decks) = (Book(add), [&[FILL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else {
            panic!("{o:?}")
        };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let seat = dec.seat;
    let all = bf.iter().map(|&c| (c, zone::battlefield(4)));
    let hand = zone::hand(usize::from(seat));
    for (id, (card, z)) in (300u32..).zip(all.chain([(CURSE, hand)])) {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, id, pack_dest(z, Pos::Bottom), Cause::Create);
        let o = cx.emit_with(&ev.with_b(u32::from(card)), &[]).unwrap();
        let sl = &mut cx.g.slots[usize::from(o.slot)];
        sl.set_controller(seat);
        sl.set_owner(seat);
        sl.status &= !(status::SICK | status::TAPPED);
    }
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    (0..count).any(|i| class_of(legal::nth(&mut cx, f, k, i).unwrap()) == class::CAST)
}

/// CR 609.4b, 601.2f: two red mana pay for the hybrid symbol and the {1} its only target adds
/// under the permission, and do not without it.
#[test]
fn a_hybrid_spell_at_a_taxed_target_is_listed_when_any_mana_pays_its_symbol() {
    assert!(listed(&[TAXER, PEAK, PEAK, LENS]), "the permission pays the symbol");
    assert!(!listed(&[TAXER, PEAK, PEAK]), "red mana is no colour of the symbol");
}
