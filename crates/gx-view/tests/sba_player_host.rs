//! Player-hosted Auras in `sba_cand` (CR 704.5m, 702.5d, 303.4d, 800.4a;
//! owner decision 12-16 00:10Z, design-1215 #3247).
//!
//! A player host (`0x8000 | seat` at incarnation 0) is legal for an Aura
//! carrying `attach::ENCHANT_PLAYER` while the seat is still in the game and
//! satisfies `Program::enchant_controller` (any player, the controller, or an
//! opponent). A permanent-only Aura or Equipment on a player host, a player
//! Aura on a permanent, a creature-Aura on a player, a departed or out-of-range
//! seat, or a stale incarnation-nonzero value all trigger their SBA checks.
//! Incremental refresh equals a full recompute on a bare `SeatLeaves`, on
//! controller change, and across rollback, with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_prog::spell::enchant;
use gx_state::event::emit::{PLAYER_HOST, RECORD_WORDS, ce_flag, dur, player_host, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, attach, layer};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::{self, obj};
use std::sync::{Mutex, MutexGuard};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

const BEAR: u16 = 1;
const CURSE_ANY: u16 = 2;
const CURSE_OPP: u16 = 3;
const CURSE_YOU: u16 = 4;
const PERM_AURA: u16 = 5;
const ANY_PERM_AURA: u16 = 6;
const GEAR: u16 = 7;
const CURSE_CREATURE: u16 = 8;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let curse = Face {
            types: ENCHANTMENT,
            attach: attach::AURA,
            enchant: attach::ENCHANT_PLAYER,
            ..Face::default()
        };
        match card {
            BEAR => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 1,
                ..Face::default()
            },
            CURSE_ANY => Face { name: 2, ..curse },
            CURSE_OPP => Face { name: 3, ..curse },
            CURSE_YOU => Face { name: 4, ..curse },
            PERM_AURA => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name: 5,
                ..Face::default()
            },
            ANY_PERM_AURA => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: 0,
                name: 6,
                ..Face::default()
            },
            GEAR => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: 7,
                ..Face::default()
            },
            CURSE_CREATURE => Face {
                types: ENCHANTMENT | CREATURE,
                power: 2,
                toughness: 2,
                name: 8,
                ..curse
            },
            _ => Face::default(),
        }
    }

    fn enchant_controller(&self, card: u16, _: u8) -> u8 {
        match card {
            CURSE_OPP => enchant::OPPONENT,
            CURSE_YOU => enchant::YOU,
            _ => enchant::ANY,
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine == 100 && i == 0 {
            return Some(Part {
                ext: 0,
                layer: layer::L2,
                op: Op::Control,
                arg: 2,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            });
        }
        None
    }
}

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
fn sc() -> MutexGuard<'static, Scratch> {
    SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap()
}

fn em_undo(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    emit::<Undo, (), St>(g, d, &mut (), &ev, &[]).unwrap()
}

fn game(n_seats: u8, cards: &[(u16, u8)]) -> (Box<St>, Box<Dv>, Vec<ObjRef>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let setup = Event::new(K::GameSetup, 0)
        .with_seat(0)
        .with_c(u32::from(n_seats));
    em(&mut g, &mut d, setup);
    let bf = zone::battlefield(N);
    let o = cards
        .iter()
        .enumerate()
        .map(|(i, &(card, owner))| {
            let ev = Event::zone_move(0, i as u32, pack_dest(bf, Pos::Top), Cause::Create)
                .with_b(u32::from(card) | u32::from(owner) << 24);
            em(&mut g, &mut d, ev)
        })
        .collect();
    (g, d, o)
}

fn attach_ev(a: ObjRef, h: ObjRef) -> Event {
    Event::new(K::Attach, 0)
        .with_a(a.to_u32())
        .with_b(h.to_u32())
}

/// Checks `[obj::AURA, obj::EQUIPMENT, obj::UNATTACHABLE]` bitmasks over slots
/// `0..n`, asserting incremental refresh equals a full recompute from `Dv::ZERO`
/// and allocates zero bytes.
fn sba_check(g: &St, d: &mut Dv, fresh: &mut Dv, n: usize) -> [u32; 3] {
    let read = |dv: &mut Dv| {
        let c = sba_cand::pull(g, dv, &Prog, &mut *sc()).expect("sba_cand builds");
        let bits = [obj::AURA, obj::EQUIPMENT, obj::UNATTACHABLE].map(|k| {
            (0..n)
                .filter(|&s| c.slots(k)[s / 8] & (1 << (s % 8)) != 0)
                .fold(0, |m, s| m | (1 << s))
        });
        (c.summary() & !sba_cand::seat_summary_mask(), bits)
    };
    let armed = gx_alloc::check::arm();
    let inc = read(d);
    assert_eq!(armed.disarm(), 0, "incremental sba_cand allocated");
    *fresh = Dv::ZERO;
    let full = read(fresh);
    assert_eq!(inc, full, "incremental equals full recompute");
    inc.1
}

/// CR 704.5m, 702.5d, 303.4d, 704.5n, 704.5p: legal player hosts stay, while
/// wrong relation, wrong host kind, creature-Aura on a player, and controller
/// changes to the enchanted player all set the right SBA bits.
#[test]
fn legal_player_host_stays_and_restrictions_are_enforced() {
    let (mut g, mut d, o) = game(
        4,
        &[
            (BEAR, 1),           // 0: permanent host
            (CURSE_ANY, 0),      // 1: enchant any player -> seat 0 (legal)
            (CURSE_ANY, 0),      // 2: enchant any player -> seat 2 (legal)
            (CURSE_OPP, 0),      // 3: enchant opponent -> seat 2 (legal, later ctl changes to 2)
            (CURSE_OPP, 0),      // 4: enchant opponent -> seat 0 (illegal: own controller)
            (CURSE_YOU, 0),      // 5: enchant you -> seat 0 (legal)
            (CURSE_YOU, 0),      // 6: enchant you -> seat 1 (illegal: not controller)
            (CURSE_ANY, 0),      // 7: enchant player -> permanent BEAR (illegal, CR 702.5d)
            (PERM_AURA, 0),      // 8: enchant creature -> seat 2 (illegal, CR 704.5m)
            (ANY_PERM_AURA, 0),  // 9: enchant permanent -> seat 2 (illegal, CR 704.5m)
            (GEAR, 0),           // 10: equipment -> seat 2 (illegal, CR 704.5n)
            (CURSE_CREATURE, 0), // 11: creature Aura -> seat 2 (unattachable, CR 303.4d, 704.5p)
        ],
    );
    em(&mut g, &mut d, attach_ev(o[1], player_host(0)));
    em(&mut g, &mut d, attach_ev(o[2], player_host(2)));
    em(&mut g, &mut d, attach_ev(o[3], player_host(2)));
    em(&mut g, &mut d, attach_ev(o[4], player_host(0)));
    em(&mut g, &mut d, attach_ev(o[5], player_host(0)));
    em(&mut g, &mut d, attach_ev(o[6], player_host(1)));
    em(&mut g, &mut d, attach_ev(o[7], o[0]));
    em(&mut g, &mut d, attach_ev(o[8], player_host(2)));
    em(&mut g, &mut d, attach_ev(o[9], player_host(2)));
    em(&mut g, &mut d, attach_ev(o[10], player_host(2)));
    em(&mut g, &mut d, attach_ev(o[11], player_host(2)));

    let mut fresh = Box::new(Dv::ZERO);
    let [aura, equip, unatt] = sba_check(&g, &mut d, &mut fresh, o.len());
    assert_eq!(
        aura,
        (1 << 4) | (1 << 6) | (1 << 7) | (1 << 8) | (1 << 9),
        "only illegal Auras are flagged under CR 704.5m"
    );
    assert_eq!(equip, 1 << 10, "Equipment on a player flags CR 704.5n");
    assert_eq!(
        unatt,
        1 << 11,
        "Creature-Aura on a player flags CR 303.4d / 704.5p"
    );

    // Public `player_host_fits` and `host_fits` agree and allocate 0 bytes.
    let v = d.view();
    let bear = chars::get(&v, 0).unwrap();
    let curse_any = chars::get(&v, 1).unwrap();
    let curse_opp = chars::get(&v, 3).unwrap();
    let perm_aura = chars::get(&v, 8).unwrap();
    let gear = chars::get(&v, 10).unwrap();
    let armed = gx_alloc::check::arm();
    assert!(sba_cand::attach::player_host_fits(&Prog, &curse_any, 0));
    assert!(sba_cand::attach::player_host_fits(&Prog, &curse_any, 2));
    assert!(sba_cand::attach::player_host_fits(&Prog, &curse_opp, 2));
    assert!(!sba_cand::attach::player_host_fits(&Prog, &curse_opp, 0));
    assert!(!sba_cand::attach::player_host_fits(&Prog, &perm_aura, 2));
    assert!(!sba_cand::attach::player_host_fits(&Prog, &gear, 2));
    assert!(!sba_cand::attach::host_fits(
        &Prog,
        (&g.slots, &v, &[]),
        (1, 0),
        &curse_any,
        &bear,
        chars::chosen::Marks::EMPTY
    ));
    assert_eq!(armed.disarm(), 0);

    // Layer-2 control effect moves slot 3 (CURSE_OPP enchanting seat 2) to seat 2: now illegal!
    let mut rec = CeRecord::ZERO;
    rec.routine = 100;
    rec.part = 0;
    rec.scope = o[3].to_u32();
    rec.set_controller(2);
    rec.dur_kind = dur::INDEFINITE;
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let ce_add = Event::new(K::CeAdd, 0).with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ce_add, &words).unwrap();
    let [aura2, equip2, unatt2] = sba_check(&g, &mut d, &mut fresh, o.len());
    assert_eq!(
        aura2,
        (1 << 3) | (1 << 4) | (1 << 6) | (1 << 7) | (1 << 8) | (1 << 9),
        "controller change to enchanted player flags enchant-opponent Curse"
    );
    assert_eq!(equip2, 1 << 10);
    assert_eq!(unatt2, 1 << 11);
}

/// CR 704.5m, 800.4a: a bare `SeatLeaves` re-tests player-hosted Auras so the
/// Curse on the departed seat joins `obj::AURA` while others stay legal, and
/// rolling back `SeatLeaves` clears it again; incremental equals full at each step.
#[test]
fn departed_player_host_flags_aura_incrementally_and_restores_on_rollback() {
    let (mut g, mut d, o) = game(
        4,
        &[
            (CURSE_ANY, 0), // 0: on seat 2 (will leave)
            (CURSE_OPP, 0), // 1: on seat 1 (stays)
            (CURSE_ANY, 1), // 2: on seat 3 (stays)
        ],
    );
    em(&mut g, &mut d, attach_ev(o[0], player_host(2)));
    em(&mut g, &mut d, attach_ev(o[1], player_host(1)));
    em(&mut g, &mut d, attach_ev(o[2], player_host(3)));

    let mut fresh = Box::new(Dv::ZERO);
    assert_eq!(sba_check(&g, &mut d, &mut fresh, o.len()), [0, 0, 0]);

    let mark = open_mark::<Undo, (), St>(&mut *g, &()).expect("open mark");
    let leave = Event::new(K::SeatLeaves, 0).with_b(1 << 2);
    em_undo(&mut g, &mut d, leave);

    // Incremental refresh on bare `SeatLeaves` flags slot 0 and equals full recompute.
    let [aura, equip, unatt] = sba_check(&g, &mut d, &mut fresh, o.len());
    assert_eq!(aura, 1 << 0, "Curse on departed seat 2 flagged by 704.5m");
    assert_eq!(equip, 0);
    assert_eq!(unatt, 0);

    // Rolling back `SeatLeaves` clears `SEAT_STATUS` and restores legality incrementally.
    rollback::<Undo, (), St>(&mut *g, &mut *d, &mut (), mark, &mut [], &[]).expect("rollback");
    assert_eq!(
        sba_check(&g, &mut d, &mut fresh, o.len()),
        [0, 0, 0],
        "rollback of SeatLeaves clears obj::AURA incrementally"
    );
}

/// CR 704.5m: an out-of-range seat or a stale incarnation-nonzero player-host
/// value in `Slot.attached` is never legal.
#[test]
fn out_of_range_or_stale_player_host_is_illegal() {
    let (mut g, mut d, o) = game(2, &[(CURSE_ANY, 0), (CURSE_ANY, 0), (CURSE_ANY, 0)]);
    // Slot 0: legal live seat 1 in a 2-seat game.
    em(&mut g, &mut d, attach_ev(o[0], player_host(1)));
    // Slot 1: seat 3 in a 2-seat game (direct store write for the defensive test).
    g.slots[1].attached = player_host(3).to_u32();
    // Slot 2: PLAYER_HOST | 1 with incarnation 1 (stale, not a player host).
    g.slots[2].attached = ObjRef {
        slot: PLAYER_HOST | 1,
        incarnation: 1,
    }
    .to_u32();

    let mut fresh = Box::new(Dv::ZERO);
    *d = Dv::ZERO;
    let [aura, equip, unatt] = sba_check(&g, &mut d, &mut fresh, o.len());
    assert_eq!(
        aura,
        (1 << 1) | (1 << 2),
        "out-of-range seat and stale incarnation-nonzero host are illegal"
    );
    assert_eq!(equip, 0);
    assert_eq!(unatt, 0);
}
