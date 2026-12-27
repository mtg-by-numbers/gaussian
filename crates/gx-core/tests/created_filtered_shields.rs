//! End-to-end execution of filtered created shields (CR 510.2, 614.1a, 614.6,
//! 615.1, 615.1a, 615.3): compiled `PreventToPlayers`, live-filter
//! `PreventToObject`, and `DieExileMatching` routines run through `Exec`,
//! `act`, `replace`, and end-of-turn cleanup.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as cr;
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::leave::{Ends, shield_ends};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::replace::result;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::shield::{CreatedShield, PreventToObject};
use gx_prog::side;
use gx_state::event::emit::DEALT_COMBAT;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::Undo;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::ReplDef;

type St = n4::Store;
type Dv = n4::Derived;
const UNIT_CR: u16 = 101;
const UNIT_ART: u16 = 102;
const UNIT_PW: u16 = 103;
const UNIT_RED: u16 = 104;
const UNIT_BLUE: u16 = 105;
const SPELL_ID: u16 = 201;

struct Prog(Vec<ReplDef>, Vec<gx_prog::filter::Filter>);

impl Prog {
    fn of(row: &layout::Row) -> Self {
        Self(row.created.iter().map(|d| ReplDef {
            kind: match d.kind {
                cr::kind::DAMAGE_DEALT => K::DamageDealt,
                cr::kind::ZONE_MOVE => K::ZoneMove,
                k => panic!("kind {k}"),
            },
            zq: d.zq, qualifier: d.qualifier, class: d.class, flags: d.flags,
            routine: d.routine, affected: d.affected, source: d.source,
        }).collect(), row.created_filters.clone())
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            UNIT_CR => Face { types: types::CREATURE, power: 2, toughness: 3, name: u32::from(card), ..Face::default() },
            UNIT_ART => Face { types: types::ARTIFACT, name: u32::from(card), ..Face::default() },
            UNIT_PW => Face { types: types::PLANESWALKER, name: u32::from(card), ..Face::default() },
            UNIT_RED => Face { types: types::CREATURE, colours: 1 << 3, power: 2, toughness: 2, name: u32::from(card), ..Face::default() },
            UNIT_BLUE => Face { types: types::CREATURE, colours: 1 << 1, power: 2, toughness: 2, name: u32::from(card), ..Face::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn has_repl_routines(&self) -> bool { !self.0.is_empty() }
    fn side_flags(&self) -> u32 { side::flag(side::SHIELD_ROW) }
    fn side_filter(&self, table: u8, key: u32) -> Option<&gx_prog::filter::Filter> {
        let mut rows = (0u8..).zip(&self.1);
        rows.find(|&(k, _)| table == side::SHIELD_ROW && key == side::key(SPELL_ID, 0, k)).map(|(_, f)| f)
    }
    fn repl_routine_at(&self, r: u16, idx: u16) -> Option<ReplDef> {
        (r == SPELL_ID).then(|| self.0.get(usize::from(idx)).copied()).flatten()
    }
}

struct World {
    prog: Prog,
    row: layout::Row,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
}

impl World {
    fn new(effects: Vec<Effect>, targets: Vec<Target>) -> Self {
        let card = Card {
            types: vec![CardType::Instant],
            abilities: vec![Ability::Spell(Body { targets, effects, ..Default::default() })],
            ..Card::default()
        };
        let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
        let prog = Prog::of(&row);
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        (g.seats[0].life, g.seats[1].life) = (20, 20);
        Self { prog, row, g, d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), next: 10 }
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(zone::battlefield(n4::N), Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        r
    }

    fn cast(&mut self, ctl: u8, t0: Option<u32>) {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(zone::stack(n4::N), Pos::Top), Cause::Create)
            .with_b(u32::from(SPELL_ID) | u32::from(ctl) << 24);
        let sp = emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[usize::from(sp.slot)].set_controller(ctl);
        self.g.slots[usize::from(sp.slot)].stack_ability = SPELL_ID;
        let (mut staged, mut payload) = ([Event::ZERO; 16], [0u16; 128]);
        let mut ctx = Context::seats(ctl, 0);
        ctx.slots[gx_prog::op::Ctx::Source as usize] = sp.to_u32();
        let work = Work { staged: &mut staged, payload: &mut payload, derive: PullCx::new(&self.prog, &mut *self.x) };
        let mut ex = Exec::new(ctx, work);
        if let Some(v) = t0 { ex.regs.r[0] = v; }
        let routine = Routine { ops: &self.row.ops, consts: &self.row.words };
        ex.run::<Undo, (), St, Rng>(&mut self.g, &mut self.d, &mut (), &mut Rng::new(Xoshiro256::from_seed(1)), &routine, 200)
            .expect("routine runs");
    }

    fn act(&mut self, ev: Event) -> Acted {
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let p = Proposal { events: &[ev], own: &[], payload: &[] };
        act::act_observed::<Undo, (), St, _>(&mut self.g, &mut self.d, &mut (), &mut pcx, p, &mut NoObserve).expect("act")
    }

    fn cleanup(&mut self) {
        let (mut ends, mut n) = ([Event::ZERO; 16], 0);
        shield_ends(&*self.g, Ends::Cleanup, |ev| { ends[n] = ev; n += 1; Ok(()) }).unwrap();
        if n > 0 {
            let mut pcx = PullCx::new(&self.prog, &mut *self.x);
            act::act::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, &ends[..n], &[], &[]).unwrap();
        }
    }
}

fn dmg(src: ObjRef, to: u32, n: u32, combat: bool) -> Event {
    let e = Event::new(K::DamageDealt, 0).with_a(src.to_u32()).with_b(to).with_c(n);
    if combat { e.with_flags(DEALT_COMBAT) } else { e }
}

fn bf(filter: Filter) -> ObjSet {
    ObjSet::Zone { zone: Zone::Battlefield, players: None, filter }
}

fn prevented(out: Acted) -> bool {
    matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0)
}

#[test]
fn prevent_to_players_respects_seat_combat_source_and_cleanup() {
    let mut w = World::new(vec![Effect::PreventToPlayers { players: PlayerSet::One(PlayerRef::You), sources: Filter::Any, combat_only: true }], vec![]);
    let (atk, mine) = (w.put_bf(UNIT_CR, 1), w.put_bf(UNIT_CR, 0));
    w.cast(0, None);
    let armed = gx_alloc::check::arm();
    assert!(prevented(w.act(dmg(atk, 0, 3, true))));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[0].life, 20);
    w.act(dmg(atk, 0, 2, false));
    w.act(dmg(atk, 1, 2, true));
    w.act(dmg(atk, mine.to_u32(), 2, true));
    assert_eq!((w.g.seats[0].life, w.g.seats[1].life, w.g.slots[usize::from(mine.slot)].damage), (18, 18, 2));
    w.cleanup();
    w.act(dmg(atk, 0, 3, true));
    assert_eq!(w.g.seats[0].life, 15);

    let mut w = World::new(vec![Effect::PreventToPlayers { players: PlayerSet::All, sources: Filter::Type(CardType::Creature), combat_only: false }], vec![]);
    let (cr, art) = (w.put_bf(UNIT_CR, 1), w.put_bf(UNIT_ART, 1));
    w.cast(0, None);
    w.act(dmg(cr, 0, 3, false));
    w.act(dmg(cr, 1, 3, false));
    assert_eq!((w.g.seats[0].life, w.g.seats[1].life), (20, 20));
    w.act(dmg(art, 0, 4, false));
    assert_eq!(w.g.seats[0].life, 16);

    let tp = Target { kind: TargetKind::Player, filter: Filter::Any, players: Players::All };
    let mut w = World::new(vec![Effect::PreventToPlayers { players: PlayerSet::One(PlayerRef::Target(0)), sources: Filter::Any, combat_only: false }], vec![tp]);
    let src = w.put_bf(UNIT_CR, 0);
    w.cast(0, Some(1));
    w.act(dmg(src, 1, 3, false));
    w.act(dmg(src, 0, 3, false));
    assert_eq!((w.g.seats[1].life, w.g.seats[0].life), (20, 17));
}

#[test]
fn prevent_to_object_filtered_covers_later_entrants_and_excludes_players() {
    let pto = |f| vec![Effect::PreventToObject(Box::new(PreventToObject { set: bf(f), combat_only: false }))];

    let mut w = World::new(pto(Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(Relation::You)])), vec![]);
    let (existing, opp) = (w.put_bf(UNIT_CR, 0), w.put_bf(UNIT_CR, 1));
    w.cast(0, None);
    let later = w.put_bf(UNIT_CR, 0);
    w.act(dmg(opp, existing.to_u32(), 2, false));
    w.act(dmg(opp, later.to_u32(), 2, false));
    w.act(dmg(existing, opp.to_u32(), 2, false));
    w.act(dmg(opp, 0, 2, false));
    assert_eq!((w.g.slots[usize::from(existing.slot)].damage, w.g.slots[usize::from(later.slot)].damage, w.g.slots[usize::from(opp.slot)].damage, w.g.seats[0].life), (0, 0, 2, 18));

    let mut w = World::new(pto(Filter::Controller(Relation::You)), vec![]);
    let opp = w.put_bf(UNIT_CR, 1);
    w.cast(0, None);
    let pw = w.put_bf(UNIT_PW, 0);
    assert!(prevented(w.act(dmg(opp, pw.to_u32(), 2, false))));
    assert!(!prevented(w.act(dmg(opp, 0, 3, false))));
    assert_eq!(w.g.seats[0].life, 17);

    let mut w = World::new(pto(Filter::Type(CardType::Creature)), vec![]);
    w.cast(0, None);
    let (cr_opp, pw) = (w.put_bf(UNIT_CR, 1), w.put_bf(UNIT_PW, 0));
    assert!(prevented(w.act(dmg(cr_opp, cr_opp.to_u32(), 2, false))));
    assert!(!prevented(w.act(dmg(cr_opp, pw.to_u32(), 2, false))));
}

#[test]
fn die_exile_matching_exiles_later_entrants_and_respects_filter_and_cleanup() {
    let die = |o: ObjRef, owner: u8| Event::zone_move(0, o.to_u32(), pack_dest(zone::graveyard(usize::from(owner)), Pos::Top), Cause::Destroy);

    let mut w = World::new(vec![Effect::DieExileMatching { objects: Filter::Type(CardType::Creature) }], vec![]);
    w.cast(0, None);
    let (later_cr, art) = (w.put_bf(UNIT_CR, 1), w.put_bf(UNIT_ART, 1));
    let armed = gx_alloc::check::arm();
    w.act(die(later_cr, 1));
    assert_eq!(armed.disarm(), 0);
    w.act(die(art, 1));
    assert_eq!((w.g.slots[usize::from(later_cr.slot)].zone, w.g.slots[usize::from(art.slot)].zone), (zone::exile(n4::N), zone::graveyard(1)));
    w.cleanup();
    let after = w.put_bf(UNIT_CR, 1);
    w.act(die(after, 1));
    assert_eq!(w.g.slots[usize::from(after.slot)].zone, zone::graveyard(1));

    let mut w = World::new(vec![Effect::DieExileMatching { objects: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Controller(Relation::Opponent)]) }], vec![]);
    w.cast(0, None);
    let (opp_cr, own_cr) = (w.put_bf(UNIT_CR, 1), w.put_bf(UNIT_CR, 0));
    w.act(die(opp_cr, 1));
    w.act(die(own_cr, 0));
    assert_eq!((w.g.slots[usize::from(opp_cr.slot)].zone, w.g.slots[usize::from(own_cr.slot)].zone), (zone::exile(n4::N), zone::graveyard(0)));
}

/// CR 105.2, 615.1, 615.3: a `CreatedShield` with `Filter::Colour` prevents
/// damage from sources of that colour while leaving other colours unprevented,
/// and expires at end-of-turn cleanup.
#[test]
fn created_shield_colour_filter_prevents_chosen_colour_only() {
    let sh = CreatedShield { sources: Filter::Colour(Colour::R), combat_only: false, gain_prevented: false };
    let mut w = World::new(vec![Effect::CreateShield(Box::new(sh))], vec![]);
    let (red, blue) = (w.put_bf(UNIT_RED, 1), w.put_bf(UNIT_BLUE, 1));
    w.cast(0, None);
    let armed = gx_alloc::check::arm();
    assert!(prevented(w.act(dmg(red, 0, 3, false))));
    assert!(!prevented(w.act(dmg(blue, 0, 3, false))));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[0].life, 17);
    w.cleanup();
    assert!(!prevented(w.act(dmg(red, 0, 3, false))));
    assert_eq!(w.g.seats[0].life, 14);
}
