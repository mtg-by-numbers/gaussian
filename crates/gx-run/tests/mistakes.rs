//! One synthetic position where each `gx_run::mistakes` counter fires and one
//! where it does not (invented cards).

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_core::legal::{self};
use gx_encode::facts::CardFacts;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing, mana_bit};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::play::{scratch::Scratch, store as lay};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

use gx_run::mistakes::{Arms, SeatCounts, Tracker, table};

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const MOSS: u16 = 1;
const BEAR: u16 = 2; // {G} 2/2 creature
const SORC: u16 = 3; // {G} sorcery
const BIG: u16 = 4; // {2}{G} 3/3 creature (uncastable on 1 land)

const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const KG: [u32; 1] = [GREEN];
const COST_G: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];
const COST_2G: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 2];

struct Book {
    ret: [Op; 2],
    add_g: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_g = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        Self { ret, add_g }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let (cost, routine) = match card {
            BEAR => (COST_G, 10),
            SORC => (COST_G, 11),
            BIG => (COST_2G, 12),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        // (types, mana value, power, toughness)
        let (types, mana_value, power, toughness) = match card {
            MOSS => (ty::LAND, 0, 0, 0),
            BEAR => (ty::CREATURE, 1, 2, 2),
            SORC => (ty::SORCERY, 1, 0, 0),
            BIG => (ty::CREATURE, 3, 3, 3),
            _ => return Face::default(),
        };
        Face {
            types,
            mana_value,
            power,
            toughness,
            ..Face::default()
        }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(match r {
            10 => BEAR,
            11 => SORC,
            12 => BIG,
            _ => return None,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 20).then(|| self.ability(MOSS, 0, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == MOSS && i == 0).then(|| Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add_g,
                consts: &KG,
                routine: 20,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

/// Runs a synthetic 4-seat game, seeding the turn-1 active seat with `bf` on
/// the battlefield and `hand` in hand once turn 1 begins, stepping through
/// `target_turns` completed turns. Returns `(turn1_seat, counts)`.
fn run_position(
    bf: &[u16],
    hand: &[u16],
    target_turns: u32,
    capped: bool,
    mut pick: impl FnMut(&[u32]) -> u16,
) -> (usize, [SeatCounts; N]) {
    let foe = Foe {
        bf: &[],
        life: 40,
    };
    run_full(bf, hand, foe, target_turns, capped, |me, _, _, codes| {
        if me { pick(codes) } else { 0 }
    })
}

/// Every other seat's battlefield and life.
#[derive(Clone, Copy)]
struct Foe<'a> {
    bf: &'a [u16],
    life: i32,
}

/// `pick(is_seeded_seat, seeded_seat, decision kind, codes)` answers every
/// turn-1 decision; later decisions take option 0.
fn run_full(
    bf: &[u16],
    hand: &[u16],
    foe: Foe<'_>,
    target_turns: u32,
    capped: bool,
    mut pick: impl FnMut(bool, usize, DecisionKind, &[u32]) -> u16,
) -> (usize, [SeatCounts; N]) {
    let book = Book::new();
    let facts = CardFacts::build(&book, 5);
    let deck = [BIG; 20];
    let decks: [&[u16]; N] = [&deck; N];
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(1));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut dec = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options { autopay: true }).expect("start");
        match step::<NoJournal, (), St, StoreRng>(&mut *g, &mut *d, &mut (), &mut env) {
            Ok(Outcome::Decision(dec)) => dec,
            other => panic!("expected first decision: {other:?}"),
        }
    };
    let active_off = core::mem::offset_of!(SeatHeader, active);
    let mut seeded: Option<usize> = None;
    let mut tr = Tracker::new();
    let mut steps = 0u32;
    while g.turn_plan.turn_no <= target_turns {
        steps += 1;
        assert!(steps < 2000, "position did not finish in 2000 steps");
        if seeded.is_none() && g.turn_plan.turn_no == 1 {
            let s0 = usize::from(g.header.seat_fields[active_off]);
            seeded = Some(s0);
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let h0 = zone::hand(s0);
            let old: Vec<u16> = cx.g.zone_slots(h0).to_vec();
            for s in old {
                let b = cx.batch().unwrap();
                let o = ObjRef {
                    slot: s,
                    incarnation: cx.g.slots[usize::from(s)].incarnation,
                };
                let ev = Event::zone_move(
                    b,
                    o.to_u32(),
                    pack_dest(zone::exile(N), Pos::Top),
                    Cause::Exile,
                );
                let _ = cx.emit(&ev);
            }
            let mut next_slot = 300u32;
            for seat in (0..N).filter(|&q| q != s0) {
                cx.g.seats[seat].life = foe.life;
            }
            let mut items = vec![(h0, hand, s0), (zone::battlefield(N), bf, s0)];
            items.extend(
                (0..N)
                    .filter(|&q| q != s0)
                    .map(|q| (zone::battlefield(N), foe.bf, q)),
            );
            for &(z, cards, own) in &items {
                for &c in cards {
                    let b = cx.batch().unwrap();
                    let ev =
                        Event::zone_move(b, next_slot, pack_dest(z, Pos::Bottom), Cause::Create)
                            .with_b(u32::from(c));
                    let o = cx.emit(&ev).unwrap();
                    let sl = &mut cx.g.slots[usize::from(o.slot)];
                    sl.set_owner(own as u8);
                    sl.set_controller(own as u8);
                    sl.status &= !gx_state::zone::status::SICK;
                    next_slot += 1;
                }
            }
        }
        let codes = legal::posed(&*x, &*g, &dec)
            .map(<[u32]>::to_vec)
            .unwrap_or_else(|| {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &book, &mut *x);
                let mut log = ();
                let mut cx =
                    Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
                let f = cx.frame(dec.frame).unwrap();
                let mut out = vec![0u32; usize::from(dec.count)];
                legal::enumerate(&mut cx, f, dec.kind, &mut legal::Sink::all(&mut out));
                out
            });
        tr.observe(&g, &book, &facts, &dec, &codes);
        let idx = if g.turn_plan.turn_no == 1 {
            let s0 = seeded.unwrap_or(0);
            pick(s0 == usize::from(dec.answerer), s0, dec.kind, &codes)
        } else {
            0
        };
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        match apply::<NoJournal, (), St, StoreRng>(&mut *g, &mut *d, &mut (), &mut env, dec.tag, idx)
        {
            Ok(Outcome::Decision(next)) => {
                tr.after(&g);
                dec = next;
            }
            Ok(Outcome::Over) => {
                tr.after(&g);
                break;
            }
            other => panic!("apply failed: {other:?}"),
        }
    }
    tr.finish(capped);
    (seeded.unwrap_or(0), tr.counts)
}

fn find_action(codes: &[u32], pred: impl Fn(Action) -> bool) -> u16 {
    codes
        .iter()
        .position(|&c| pred(decode(c)))
        .map_or(0, |i| i as u16)
}

/// Casts when a cast is offered; while paying, taps a land (a `Pass` there
/// would cancel the cast); otherwise passes.
fn cast_and_pay(codes: &[u32]) -> u16 {
    let cast = find_action(codes, |a| matches!(a, Action::Cast { .. }));
    if cast != 0 {
        return cast;
    }
    find_action(codes, |a| matches!(a, Action::Mana { .. }))
}

#[test]
fn held_creature_fires_and_does_not_fire() {
    let (s, fired) = run_position(&[MOSS], &[BEAR], 1, false, |_| 0);
    assert_eq!(fired[s].own_turns, 1);
    assert_eq!(fired[s].held_creature, 1);
    assert_eq!(fired[s].unspent_mana, 1);

    let (s, cast) = run_position(&[MOSS], &[BEAR], 1, false, cast_and_pay);
    assert_eq!(cast[s].held_creature, 0);
    assert_eq!(cast[s].unspent_mana, 0);

    let (s, uncastable) = run_position(&[MOSS], &[BIG], 1, false, |_| 0);
    assert_eq!(uncastable[s].held_creature, 0);
}

#[test]
fn unspent_mana_fires_and_does_not_fire() {
    let (s, fired) = run_position(&[MOSS], &[SORC], 1, false, |_| 0);
    assert_eq!(fired[s].unspent_mana, 1);
    assert_eq!(fired[s].held_creature, 0);

    let (s, cast) = run_position(&[MOSS], &[SORC], 1, false, cast_and_pay);
    assert_eq!(cast[s].unspent_mana, 0);
}

#[test]
fn missed_land_fires_and_does_not_fire() {
    let (s, fired) = run_position(&[], &[MOSS], 1, false, |_| 0);
    assert_eq!(fired[s].missed_land, 1);

    let (s, played) = run_position(&[], &[MOSS], 1, false, |codes| {
        find_action(codes, |a| matches!(a, Action::PlayLand { .. }))
    });
    assert_eq!(played[s].missed_land, 0);
}

#[test]
fn rounds_and_capped_share_fire_and_do_not_fire() {
    let (s1, one_round) = run_position(&[], &[], 4, false, |_| 0);
    assert_eq!(one_round[s1].rounds, 1);
    assert_eq!(one_round[s1].capped, 0);

    let (s2, two_rounds_capped) = run_position(&[], &[], 8, true, |_| 0);
    assert_eq!(two_rounds_capped[s2].rounds, 2);
    assert_eq!(two_rounds_capped[s2].capped, 1);

    let mut arms: Arms = BTreeMap::new();
    arms.insert(
        "arm_a".to_owned(),
        BTreeMap::from([(1, one_round[s1]), (2, two_rounds_capped[s2])]),
    );
    let out = table(&arms);
    assert!(out.contains("held_creature (/100 turns)"), "{out}");
    assert!(out.contains("missed_block (/100 turns)"), "{out}");
}

fn first(codes: &[u32], pred: impl Fn(Action) -> bool) -> u16 {
    find_action(codes, pred)
}

/// The seeded seat declares one attack at `target(s0)` (or none when `at` is
/// `None`); the defender answers blocks with `block`.
fn fight(
    bf: &[u16],
    foe: Foe<'_>,
    attack: bool,
    block: bool,
) -> (usize, [SeatCounts; N]) {
    run_full(bf, &[], foe, 1, false, |me, s0, kind, codes| match kind {
        DecisionKind::DeclareAttackers if me => {
            if attack {
                let at = (s0 + 1) % N;
                first(codes, |a| {
                    matches!(a, Action::Attack { target: Ref::Seat(t), .. } if usize::from(t) == at)
                })
            } else {
                first(codes, |a| a == Action::Done)
            }
        }
        DecisionKind::DeclareBlockers if !me && block => {
            first(codes, |a| matches!(a, Action::Block { .. }))
        }
        DecisionKind::DeclareBlockers if !me => first(codes, |a| a == Action::Done),
        _ => 0,
    })
}

#[test]
fn lethal_missed_fires_and_does_not_fire() {
    let open = Foe { bf: &[], life: 2 };
    let (s, held) = fight(&[BEAR], open, false, true);
    assert_eq!(held[s].lethal_missed, 1);

    let (s, hit) = fight(&[BEAR], open, true, true);
    assert_eq!(hit[s].lethal_missed, 0);

    let guarded = Foe { bf: &[BEAR], life: 2 };
    let (s, blocked) = fight(&[BEAR], guarded, false, true);
    assert_eq!(blocked[s].lethal_missed, 0);

    let healthy = Foe { bf: &[], life: 5 };
    let (s, short) = fight(&[BEAR], healthy, false, true);
    assert_eq!(short[s].lethal_missed, 0);
}

#[test]
fn open_attack_fires_and_does_not_fire() {
    let open = Foe { bf: &[], life: 5 };
    let (s, idle) = fight(&[BEAR], open, false, true);
    assert_eq!(idle[s].open_attack, 1);

    let (s, hit) = fight(&[BEAR], open, true, true);
    assert_eq!(hit[s].open_attack, 0);

    let guarded = Foe { bf: &[BEAR], life: 5 };
    let (s, g) = fight(&[BEAR], guarded, false, true);
    assert_eq!(g[s].open_attack, 0);

    let (s, none) = fight(&[], open, false, true);
    assert_eq!(none[s].open_attack, 0);
}

#[test]
fn missed_block_fires_and_does_not_fire() {
    let foe = Foe { bf: &[BEAR], life: 2 };
    let (s, skip) = fight(&[BEAR], foe, true, false);
    assert_eq!(skip[(s + 1) % N].missed_block, 1);

    let (s, took) = fight(&[BEAR], foe, true, true);
    assert_eq!(took[(s + 1) % N].missed_block, 0);

    let bare = Foe { bf: &[], life: 2 };
    let (s, none) = fight(&[BEAR], bare, true, false);
    assert_eq!(none[(s + 1) % N].missed_block, 0);

    let healthy = Foe { bf: &[BEAR], life: 5 };
    let (s, small) = fight(&[BEAR], healthy, true, false);
    assert_eq!(small[(s + 1) % N].missed_block, 0);
}
