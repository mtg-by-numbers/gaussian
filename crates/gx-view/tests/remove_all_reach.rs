//! A live removal of abilities walks only the slots an entry can reach (06
//! "Incremental behaviour", `chars::seed::reached`; CR 613.1f, 613.6,
//! 611.3a): after each event of a seeded sequence, with a removal live on
//! the battlefield, from an Aura or from a resolved effect, the incremental
//! `chars` equals a refresh from zero, and a library slot nothing reaches is
//! never walked. The board holds what a removal reaches through: a lord, a
//! static that works from the graveyard, a characteristic-defining ability
//! that works in every zone (604.3), and a static whose own layer-4 change
//! has started before its source loses its abilities (613.6).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer, zone_bit};
use gx_view::chars;
use gx_view::derive::{self, Buffer, Pull, ViewId};

/// Invented cards: a 2/2 with no statics; a lord (other creatures you
/// control get +1/+1); a static that works from its owner's graveyard
/// (creatures you control get +1/+0); a 0/0 whose characteristic-defining
/// ability makes it 4/4 in every zone; a 2/2 that is an artifact too (its
/// own layer-4 static); a removal of abilities on the battlefield
/// (creatures lose all abilities) and one from an Aura (the enchanted
/// creature loses all abilities).
const PLAIN: u16 = 1;
const LORD: u16 = 2;
const YARD: u16 = 3;
const STAR: u16 = 4;
const SELF_TYPE: u16 = 5;
const HUSH: u16 = 6;
const MUZZLE: u16 = 7;
/// A resolved effect: the named object loses all abilities.
const ROUTINE_HUSH_ONE: u16 = 100;

const fn st1(routine: u16, zones: u8) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones,
    }]
}

const fn part(layer: u8, op: Op, arg: u64, (p, t): (i16, i16), cda: bool, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda,
        filter,
    }
}

const CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};
const YOURS: Filter = Filter {
    ctl: Rel::You,
    ..CREATURES
};

const S_LORD: [Static; 1] = st1(2, 0);
const S_YARD: [Static; 1] = st1(3, zone_bit::GRAVEYARD);
const S_STAR: [Static; 1] = st1(4, zone_bit::ALL);
const S_SELF_TYPE: [Static; 1] = st1(5, 0);
const S_HUSH: [Static; 1] = st1(6, 0);
const S_MUZZLE: [Static; 1] = st1(7, 0);

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        if card == MUZZLE {
            return Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            };
        }
        let size = if card == STAR { 0 } else { 2 };
        Face {
            types: CREATURE,
            power: size,
            toughness: size,
            name,
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            LORD => &S_LORD,
            YARD => &S_YARD,
            STAR => &S_STAR,
            SELF_TYPE => &S_SELF_TYPE,
            HUSH => &S_HUSH,
            MUZZLE => &S_MUZZLE,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            2 => part(
                layer::L7C,
                Op::ModPt,
                0,
                (1, 1),
                false,
                Filter {
                    other: true,
                    ..YOURS
                },
            ),
            3 => part(layer::L7C, Op::ModPt, 0, (1, 0), false, YOURS),
            4 => part(layer::L7A, Op::SetPt, 0, (4, 4), true, Filter::SELF),
            5 => part(
                layer::L4,
                Op::AddTypes,
                u64::from(ARTIFACT),
                (0, 0),
                false,
                Filter::SELF,
            ),
            6 => part(layer::L6, Op::RemoveAll, 0, (0, 0), false, CREATURES),
            7 => part(layer::L6, Op::RemoveAll, 0, (0, 0), false, Filter::ATTACHED),
            ROUTINE_HUSH_ONE => part(layer::L6, Op::RemoveAll, 0, (0, 0), false, CREATURES),
            _ => return None,
        })
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("emit");
}

fn create_in(g: &mut St, d: &mut Dv, slot: usize, card: u16, seat: u8, to: u8) -> u32 {
    let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
        .with_b(u32::from(card) | (u32::from(seat) << 24));
    em(g, d, ev, &[]);
    slot as u32 | (u32::from(g.slots[slot].incarnation) << 16)
}

fn obj(g: &St, slot: usize) -> u32 {
    slot as u32 | (u32::from(g.slots[slot].incarnation) << 16)
}

/// Writes record row `k`: the object `scope` names loses all abilities.
fn add_record(g: &mut St, d: &mut Dv, k: u32, (src, scope): (u32, u32), ctl: u8) {
    let mut rec = CeRecord::ZERO;
    rec.src = src;
    rec.scope = scope;
    rec.routine = ROUTINE_HUSH_ONE;
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    em(g, d, Event::new(K::CeAdd, 0).with_c(k), &words);
}

/// Every slot's `chars` entry, its history (`gen`, `changed`) aside.
fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).unwrap_or(ChEntry::ZERO);
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// One seeded step: an object moved between its owner's graveyard and hand
/// and the battlefield, a tap, a counter, a control change, the Aura moved
/// to another host, or a resolved removal naming one object.
fn step(rng: &mut Xoshiro256, g: &mut St, d: &mut Dv, (used, records): (usize, &mut u32)) {
    let seat = rng.below(2) as u8;
    let any = rng.below(used as u32) as usize;
    let on_field = |g: &St, si: usize| g.slots[si].zone == zone::battlefield(N);
    match rng.below(8) {
        0..=2 => {
            let owner = usize::from(g.slots[any].owner());
            let to = match rng.below(3) {
                0 => zone::graveyard(owner),
                1 => zone::hand(owner),
                _ => zone::battlefield(N),
            };
            if g.slots[any].zone != to {
                let ev = Event::zone_move(0, obj(g, any), pack_dest(to, Pos::Top), Cause::Effect);
                em(g, d, ev, &[]);
            }
        }
        3 if on_field(g, any) => em(g, d, Event::new(K::Tap, 0).with_a(obj(g, any)), &[]),
        4 if on_field(g, any) => {
            let ev = Event::new(K::AddCounters, 0)
                .with_seat(SEAT_NONE)
                .with_a(obj(g, any))
                .with_c(1 | (1 << 8));
            em(g, d, ev, &[]);
        }
        5 if on_field(g, any) => {
            let ev = Event::new(K::ControlChange, 0)
                .with_a(obj(g, any))
                .with_seat(seat);
            em(g, d, ev, &[]);
        }
        6 if any != 0 && on_field(g, any) && on_field(g, 0) => {
            let ev = Event::new(K::Attach, 0)
                .with_a(obj(g, 0))
                .with_b(obj(g, any));
            em(g, d, ev, &[]);
        }
        7 if on_field(g, any) && *records < 8 => {
            add_record(g, d, *records, (obj(g, any), obj(g, any)), seat);
            *records += 1;
        }
        _ => {}
    }
}

#[test]
fn a_live_removal_walks_what_entries_reach_and_matches_a_rebuild() {
    let mut rng = Xoshiro256::from_seed(0x7c2e_0613);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let (mut narrowed, mut walked_all, mut checked) = (0usize, 0usize, 0usize);
    let armed = gx_alloc::check::arm();
    for game in 0..24 {
        *g = St::EMPTY;
        *d = Dv::ZERO;
        g.header.seat_fields[0] = N as u8;
        // Slot 0 the Aura, slot 1 its host; a removal on the battlefield in
        // half the games; slots 2 to 13 mixed, under two seats so a lord has
        // members; slot 14 a library card nothing reaches.
        let aura = create_in(&mut g, &mut d, 0, MUZZLE, 0, zone::battlefield(N));
        let host = create_in(&mut g, &mut d, 1, SELF_TYPE, 0, zone::battlefield(N));
        em(
            &mut g,
            &mut d,
            Event::new(K::Attach, 0).with_a(aura).with_b(host),
            &[],
        );
        for si in 2..14 {
            let card = match si {
                2 if game % 2 == 0 => HUSH,
                3 => LORD,
                4 => STAR,
                5 => YARD,
                _ => [PLAIN, LORD, SELF_TYPE, STAR][rng.below(4) as usize],
            };
            let seat = rng.below(2) as u8;
            let to = match si {
                5 | 6 => zone::graveyard(usize::from(seat)),
                7 => zone::hand(usize::from(seat)),
                _ => zone::battlefield(N),
            };
            create_in(&mut g, &mut d, si, card, seat, to);
        }
        let quiet = 14;
        create_in(&mut g, &mut d, quiet, PLAIN, 0, zone::library(0));
        derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("first pull");
        let mut records = 0;
        for _ in 0..40 {
            step(&mut rng, &mut g, &mut d, (quiet, &mut records));
            derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Ce).expect("ce");
            let live = gx_view::ce::has_remove_all(&d.view());
            let wide = d.ce_orders[2] & 2 != 0;
            let pull = derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("chars");
            // R is every slot (a source whose controller or abilities may
            // have moved, `widen_reach`), or leaves the library slot out.
            if let Pull::Refreshed { entries, .. } = pull
                && live
                && !wide
            {
                let n = entries as usize;
                assert!(n <= quiet || n == quiet + 1, "game {game}: |R| {n}");
                narrowed += usize::from(n <= quiet);
                walked_all += usize::from(n > quiet);
            }
            *full = Dv::ZERO;
            derive::pull(&*g, &mut *full, &Prog, &mut *x, ViewId::Chars).expect("rebuild");
            for si in 0..S {
                assert_eq!(entry(&d, si), entry(&full, si), "game {game} slot {si}");
            }
            checked += 1;
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert!(checked == 24 * 40);
    println!("under a live removal: {narrowed} narrow refreshes, {walked_all} of every slot");
    assert!(
        narrowed > 200,
        "narrow refreshes under a live removal: {narrowed}"
    );
}
