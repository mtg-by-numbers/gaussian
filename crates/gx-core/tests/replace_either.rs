//! `ReplacementEvent::Either` zone replacement (CR 614.1a, 614.6): opponent-owned
//! nontoken creatures dying (`Die`) and opponent-owned creature cards not on the
//! battlefield going to a graveyard (`ToGraveyard`) are exiled instead.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as c;
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType::Creature, Filter, Relation::Opponent, Zone::Battlefield};
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{ReplDef, filter};

const _: () =
    assert!(c::filter::OPPONENT_OWNED_NONTOKEN_CREATURE == filter::OPPONENT_OWNED_NONTOKEN_CREATURE);

const WARDEN: u16 = 1;
const BEAR: u16 = 2;
const RELIC: u16 = 3;

struct Prog(Vec<ReplDef>);

impl Prog {
    fn new() -> Self {
        let card = Card {
            types: vec![Creature],
            abilities: vec![
                Ability::Replacement(Repl::DiesInstead {
                    objects: Filter::AllOf(vec![
                        Filter::Type(Creature),
                        Filter::Owner(Opponent),
                        Filter::Not(Box::new(Filter::Token)),
                    ]),
                    to: Destination::Exile,
                }),
                Ability::Replacement(Repl::ToGraveyardInstead {
                    objects: Filter::AllOf(vec![
                        Filter::Type(Creature),
                        Filter::Not(Box::new(Filter::Zone(Battlefield))),
                        Filter::Owner(Opponent),
                    ]),
                    to: Destination::Exile, uncycled: false,
                }),
            ],
            ..Card::default()
        };
        let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
        let defs = row.repl.iter().map(|d| ReplDef {
            kind: K::ZoneMove,
            zq: d.zq,
            qualifier: d.qualifier,
            class: d.class,
            flags: d.flags,
            routine: d.routine,
            affected: d.affected,
            source: d.source,
        });
        Self(defs.collect())
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if card == RELIC { types::ARTIFACT } else { types::CREATURE };
        Face { types, power: 2, toughness: 2, name: u32::from(card), ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn has_repl_defs(&self) -> bool { true }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        if card == WARDEN { &self.0 } else { &[] }
    }
}

fn spawn(g: &mut n4::Store, d: &mut n4::Derived, next: &mut u32, s: (u16, u8, u8, u8, bool)) -> ObjRef {
    let mut ev = Event::zone_move(0, *next, pack_dest(s.3, Pos::Top), Cause::Create)
        .with_b(u32::from(s.0) | u32::from(s.1) << 24);
    *next += 1;
    if s.4 {
        ev = ev.with_flags(CREATE_TOKEN);
    }
    let r = emit::<NoJournal, (), n4::Store>(g, d, &mut (), &ev, &[]).unwrap();
    g.slots[usize::from(r.slot)].set_controller(s.2);
    r
}

#[test]
fn opponent_owned_nontoken_creatures_are_exiled_from_battlefield_and_other_zones() {
    let (bf, exile) = (zone::battlefield(n4::N), zone::exile(n4::N));
    let (gy0, gy1) = (zone::graveyard(0), zone::graveyard(1));
    let (h0, h1, l1) = (zone::hand(0), zone::hand(1), zone::library(1));
    let prog = Prog::new();
    let (mut g, mut d, mut x, mut next) = (
        Box::new(n4::Store::EMPTY),
        Box::new(n4::Derived::ZERO),
        Box::new(Scratch::ZERO),
        0u32,
    );
    spawn(&mut g, &mut d, &mut next, (WARDEN, 0, 0, bf, false));
    let cases = [
        (BEAR, 1, 1, bf, false, Cause::Destroy, exile),
        (BEAR, 1, 0, bf, false, Cause::Destroy, exile),
        (BEAR, 1, 1, h1, false, Cause::Discard, exile),
        (BEAR, 1, 1, l1, false, Cause::Mill, exile),
        (BEAR, 1, 1, bf, true, Cause::Destroy, gy1),
        (RELIC, 1, 1, h1, false, Cause::Discard, gy1),
        (BEAR, 0, 1, bf, false, Cause::Destroy, gy0),
        (BEAR, 0, 0, h0, false, Cause::Discard, gy0),
    ];
    for (card, owner, ctl, from, token, cause, want) in cases {
        let obj = spawn(&mut g, &mut d, &mut next, (card, owner, ctl, from, token));
        let dest = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        let rows = [Event::zone_move(0, obj.to_u32(), dest, cause)];
        let p = Proposal { events: &rows, own: &[], payload: &[] };
        let mut pcx = PullCx::new(&prog, &mut *x);
        let armed = gx_alloc::check::arm();
        let out = act::act_observed::<NoJournal, (), n4::Store, _>(
            &mut g, &mut d, &mut (), &mut pcx, p, &mut NoObserve,
        )
        .expect("act");
        assert_eq!(armed.disarm(), 0, "no allocation");
        assert!(matches!(out, Acted::Done { .. }));
        assert_eq!(g.slots[usize::from(obj.slot)].zone, want);
    }
}
