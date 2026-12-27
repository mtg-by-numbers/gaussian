//! Per-object this-turn history recording and filter evaluation (CR 120.2a,
//! 120.3, 120.3d, 400.7, 403.4, 508.4, 508.6, 608.2h, 701.15a).

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::act::{self, Acted};
use gx_core::control::step::id as step_id;
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::target;
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{On, Spell, Target, Trigger};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::facts;
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{
    Face, Filter as PartFilter, Op as PartOp, Part, Program, Static, layer, zone_bit,
};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, PullCx, ViewId};

const VANILLA: u16 = 201;
const INFECTER: u16 = 202;
const SPELL_CARD: u16 = 204;
const ENTERED_LORD: u16 = 205;
const DIES_WATCHER: u16 = 206;
const LORD_ROUTINE: u16 = 700;
const DIES_ROUTINE: u16 = 701;

const ENT: facts::Field = facts::ENTERED_THIS_TURN;
const WAS: facts::Field = facts::WAS_DEALT_DAMAGE_THIS_TURN;
const ATK: facts::Field = facts::ATTACKED_THIS_TURN;
const DLT: facts::Field = facts::DEALT_DAMAGE_THIS_TURN;

fn history_filter(kind: u8, eq: bool) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: if eq { cmp::EQ } else { cmp::NE },
        value: if kind == atom::FACT { atom::fact::ENTERED } else { 1 },
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct HistProg {
    lord: Filter,
    dies: Filter,
}

impl Program for HistProg {
    fn face(&self, card: u16, _: u8) -> Face {
        let cr = |power, toughness, keywords| Face { types: CREATURE, power, toughness, keywords, ..Default::default() };
        match card {
            VANILLA => cr(2, 2, 0),
            INFECTER => cr(1, 1, kw::INFECT),
            ENTERED_LORD | DIES_WATCHER => cr(1, 1, 0),
            SPELL_CARD => Face { types: INSTANT, ..Default::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        const S: [Static; 1] = [Static { routine: LORD_ROUTINE, parts: 1, zones: 0 }];
        if card == ENTERED_LORD { &S } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == LORD_ROUTINE && i == 0).then_some(Part {
            layer: layer::L7C, op: PartOp::ModPt, arg: 0, ext: 0, p: 1, t: 1, from_regs: false, cda: false,
            filter: PartFilter { types_any: CREATURE, ..Default::default() },
        })
    }
    fn has_part_filters(&self) -> bool { true }
    fn part_filter(&self, r: u16, i: u8) -> Option<&Filter> { (r == LORD_ROUTINE && i == 0).then_some(&self.lord) }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == DIES_WATCHER && i == 0).then_some(Trigger {
            on: On::Die, seat: 0, this: 0, filter: self.dies,
            effect: Spell { routine: DIES_ROUTINE, ..Spell::EMPTY },
        })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == DIES_ROUTINE).then(|| self.trigger(DIES_WATCHER, 0, 0)).flatten()
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
}

struct Rig {
    prog: HistProg,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
}

impl Rig {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        g.turn_plan.turn_no = 1;
        (g.seats[0].life, g.seats[1].life) = (20, 20);
        Self {
            prog: HistProg {
                lord: history_filter(atom::FACT, true),
                dies: history_filter(atom::WAS_DEALT_DAMAGE_THIS_TURN, true),
            },
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
        }
    }
    /// Setup at turn 0: the object did not enter this turn (CR 403.4).
    fn put(&mut self, slot: u16, card: u16, owner: u8, dest: u8) -> ObjRef {
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(dest, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let turn = std::mem::replace(&mut self.g.turn_plan.turn_no, 0);
        let made = emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.turn_plan.turn_no = turn;
        made
    }
    fn act(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let res = act::act::<J, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, rows, &[], &[])
            .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        assert!(matches!(res, Acted::Done { .. }));
    }
    fn flag(&self, slot: usize, f: facts::Field) -> u64 {
        facts::get(self.g.facts[slot], f)
    }
}

#[test]
fn battlefield_entry_sets_entered_this_turn_and_non_entries_do_not() {
    let mut r = Rig::new();
    let bf = zone::battlefield(n4::N);
    let in_hand = r.put(0, VANILLA, 0, zone::hand(0));
    assert_eq!(r.flag(0, ENT), 0);
    let snap = *r.g;
    let m = open_mark::<J, (), St>(&mut r.g, &()).unwrap();
    let play = Event::zone_move(0, in_hand.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Play);
    r.act(&[play]);
    assert_eq!(r.flag(0, ENT), 1);
    rollback::<J, (), St>(&mut r.g, &mut r.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*r.g == snap, "rollback across entry is byte-equal");
    r.act(&[play]);
    let tok = Event::zone_move(0, 1, pack_dest(bf, Pos::Bottom), Cause::Create)
        .with_b(u32::from(VANILLA));
    r.act(&[tok]);
    assert_eq!((r.flag(0, ENT), r.flag(1, ENT)), (1, 1));
    let (c2, old) = (r.put(2, VANILLA, 0, zone::hand(0)), r.put(3, VANILLA, 0, bf));
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    r.act(&[Event::zone_move(0, c2.to_u32(), gy, Cause::Discard)]);
    r.act(&[Event::new(K::PhaseOut, 0).with_a(old.to_u32())]);
    r.act(&[Event::new(K::PhaseIn, 0).with_a(old.to_u32())]);
    assert_eq!((r.flag(2, ENT), r.flag(3, ENT)), (0, 0));
}

#[test]
fn damage_dealt_sets_source_and_recipient_bits_including_infect_and_regen_and_skips_prevented() {
    let mut r = Rig::new();
    let bf = zone::battlefield(n4::N);
    let (src, dst) = (r.put(0, VANILLA, 0, bf), r.put(1, VANILLA, 1, bf));
    let (inf, inf_dst) = (r.put(2, INFECTER, 0, bf), r.put(3, VANILLA, 1, bf));
    let (spell, spell_dst) = (r.put(4, SPELL_CARD, 0, zone::stack(n4::N)), r.put(5, VANILLA, 1, bf));
    let (p_src, zero_dst) = (r.put(6, VANILLA, 0, bf), r.put(7, VANILLA, 1, bf));
    let dmg_ev = |a: ObjRef, b: u32, n: u32| Event::new(K::DamageDealt, 0).with_a(a.to_u32()).with_b(b).with_c(n);

    let snap = *r.g;
    let m = open_mark::<J, (), St>(&mut r.g, &()).unwrap();
    r.act(&[dmg_ev(src, dst.to_u32(), 1)]);
    assert_eq!((r.flag(0, DLT), r.flag(0, WAS), r.flag(1, WAS), r.flag(1, DLT)), (1, 0, 1, 0));
    rollback::<J, (), St>(&mut r.g, &mut r.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*r.g == snap, "rollback across damage is byte-equal");

    // Clearing marked damage (regeneration, CR 701.15a) keeps WAS_DEALT_DAMAGE_THIS_TURN.
    r.act(&[dmg_ev(src, dst.to_u32(), 1)]);
    r.act(&[Event::new(K::ClearDamage, 0).with_a(dst.to_u32())]);
    assert_eq!((r.g.slots[1].damage, r.flag(1, WAS)), (0, 1));

    // Infect (CR 120.3d: -1/-1 counters, 0 marked damage), stack spell, player target, 0 damage.
    r.act(&[dmg_ev(inf, inf_dst.to_u32(), 1)]);
    assert_eq!((r.g.slots[3].damage, r.flag(2, DLT), r.flag(3, WAS)), (0, 1, 1));
    r.act(&[dmg_ev(spell, spell_dst.to_u32(), 1)]);
    assert_eq!((r.flag(4, DLT), r.flag(5, WAS)), (0, 1));
    r.act(&[dmg_ev(p_src, 1, 2)]);
    assert_eq!(r.flag(6, DLT), 1);
    r.act(&[dmg_ev(zero_dst, zero_dst.to_u32(), 0)]);
    assert_eq!((r.flag(7, DLT), r.flag(7, WAS)), (0, 0));
}

#[test]
fn declared_attacker_sets_attacked_this_turn_and_put_attacking_does_not() {
    let mut w = W::new(3608);
    let (act, opp) = (w.active(), next_seat(w.active()));
    let (attacker, idle, put_in) = (w.create(BEAR, act), w.create(BEAR, act), w.create(BEAR, act));
    let o = w.declare_attackers(&[(attacker, opp)]);
    assert!(matches!(
        w.until(o, |w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == step_id::ATTACKERS),
        Outcome::Decision(_)
    ));
    assert_eq!(facts::get(w.g.facts[usize::from(attacker.slot)], ATK), 1);
    assert_eq!(facts::get(w.g.facts[usize::from(idle.slot)], ATK), 0);

    // Put onto battlefield attacking (CR 508.4) does not set ATTACKED_THIS_TURN.
    let put_atk = Event::new(K::DeclareAttacker, 1)
        .with_a(put_in.to_u32())
        .with_b(u32::from(opp))
        .with_seat(act)
        .with_c(u32::from(opp) + 1)
        .with_flags(1); // `flags` bit 0: entered, not declared (the row's `ENTERED` is 32)
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &put_atk, &[]).unwrap();
    assert_eq!(facts::get(w.g.facts[usize::from(put_in.slot)], ATK), 0);

    // Survives removal from combat and combat end (CR 506.4, 508.6).
    let rem = Event::new(K::RemoveFromCombat, 1).with_a(attacker.to_u32());
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &rem, &[]).unwrap();
    let turn0 = w.g.turn_plan.turn_no;
    let o = w.step();
    assert!(matches!(
        w.until(o, |w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == step_id::MAIN2),
        Outcome::Decision(_)
    ));
    assert_eq!((w.g.turn_plan.turn_no, facts::get(w.g.facts[usize::from(attacker.slot)], ATK)), (turn0, 1));
}

#[test]
fn filter_sites_read_turn_history_for_targets_exec_triggers_and_statics() {
    let mut r = Rig::new();
    let bf = zone::battlefield(n4::N);
    let entered_h = r.put(0, VANILLA, 0, zone::hand(0));
    r.act(&[Event::zone_move(0, entered_h.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Play)]);
    let entered = ObjRef { slot: 0, incarnation: r.g.slots[0].incarnation };
    let old = r.put(1, VANILLA, 0, bf);
    let lord = r.put(2, ENTERED_LORD, 0, bf);
    let _watcher = r.put(3, DIES_WATCHER, 0, bf);

    // 1. Static scope (`gx_view::chars::scope`): ENTERED_LORD pumps only `entered` (+1/+1 -> 3/3).
    {
        let mut pcx = PullCx::new(&r.prog, &mut *r.x);
        pcx.pull(&*r.g, &mut *r.d, ViewId::Chars).unwrap();
        let v = r.d.view();
        assert_eq!((chars::power(&v, 0), chars::power(&v, 1), chars::power(&v, usize::from(lord.slot))), (Some(3), Some(2), Some(1)));
    }
    // 2. Target legality (`gx_core::target::legal_from`): positive and negated ENTERED_THIS_TURN.
    {
        let (mut rng, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut rng, &r.prog, &mut *r.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut r.g, &mut r.d, &mut log, &mut env);
        let pos = Target { filter: history_filter(atom::FACT, true), ..Target::plain(zone_bit::BATTLEFIELD, CREATURE, false) };
        let neg = Target { filter: history_filter(atom::FACT, false), ..pos };
        assert!(target::legal_from(&mut cx, &pos, entered.to_u32(), (0, 0), 0, 0).unwrap());
        assert!(!target::legal_from(&mut cx, &pos, old.to_u32(), (0, 0), 0, 0).unwrap());
        assert!(!target::legal_from(&mut cx, &neg, entered.to_u32(), (0, 0), 0, 0).unwrap());
        assert!(target::legal_from(&mut cx, &neg, old.to_u32(), (0, 0), 0, 0).unwrap());
    }
    // 3. Exec `COUNT` + `TEST` (`exec::each` + `exec::choice`).
    {
        let f_pos = history_filter(atom::FACT, true);
        let mut ops = [Op::ZERO; 16];
        let n = assemble("COUNT r0, #0\nTEST r1, #0, r2\nTEST r3, #0, r4\nRET", &mut ops).unwrap();
        let mut words = vec![0u32; f_pos.words()];
        f_pos.encode(&mut words);
        let routine = Routine { ops: &ops[..=n], consts: &words };
        let (mut staged, mut payload) = ([Event::ZERO; 32], [0u16; 64]);
        let mut ex = Exec::new(Context::seats(0, 0), Work { staged: &mut staged, payload: &mut payload, derive: PullCx::new(&r.prog, &mut *r.x) });
        (ex.regs.r[2], ex.regs.r[4]) = (entered.to_u32(), old.to_u32());
        let mut rng = StoreRng;
        ex.run::<J, (), St, _>(&mut r.g, &mut r.d, &mut (), &mut rng, &routine, 1000).unwrap();
        assert_eq!((ex.regs.r[0], ex.regs.r[1], ex.regs.r[3]), (1, 1, 0));
    }
    // 4. Dies trigger filter (`trigger::program`): fires only for `old` (WAS_DEALT_DAMAGE_THIS_TURN).
    r.act(&[Event::new(K::DamageDealt, 0).with_a(entered.to_u32()).with_b(old.to_u32()).with_c(1)]);
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    r.act(&[
        Event::zone_move(0, old.to_u32(), gy, Cause::Destroy),
        Event::zone_move(0, entered.to_u32(), gy, Cause::Destroy),
    ]);
    let pending: Vec<_> = r.g.pending.iter().filter(|p| p.ability == DIES_ROUTINE).collect();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].subject, old.to_u32());
}
