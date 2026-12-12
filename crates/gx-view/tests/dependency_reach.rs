//! A live layer dependency pair walks only the slots an entry can reach (06
//! "A live removal of abilities walks what the entries reach"; CR 613.8a):
//! after each event of a seeded sequence the incremental `chars` equals a
//! refresh from zero, and a library slot nothing reaches is not walked. The
//! pair sits in layer 4: one static makes creatures artifacts, another makes
//! artifacts enchantments, and a layer-7 static reads what both wrote.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, Pull, ViewId};

/// `ce`'s `SPECIAL` word and its `TYPES_REACHED` bit (06 "Header bits").
fn pair_live(d: &Dv) -> bool {
    u32::from_le_bytes(core::array::from_fn(|i| d.ce_orders[8 + i])) & 128 != 0
}

/// Invented cards: a 2/2; "creatures you control are artifacts too";
/// "artifacts are enchantments too" (it depends on the one before); and
/// "enchantments get +1/+1".
const PLAIN: u16 = 1;
const MAKER: u16 = 2;
const READER: u16 = 3;
const LORD: u16 = 4;

const fn one(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const STATICS: [[Static; 1]; 3] = [one(MAKER), one(READER), one(LORD)];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            MAKER..=LORD => &STATICS[usize::from(card - MAKER)],
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (l, op, arg, size, types, ctl) = match (routine, i) {
            (MAKER, 0) => (layer::L4, Op::AddTypes, ARTIFACT, 0, CREATURE, Rel::You),
            (READER, 0) => (layer::L4, Op::AddTypes, ENCHANTMENT, 0, ARTIFACT, Rel::Any),
            (LORD, 0) => (layer::L7C, Op::ModPt, 0, 1, ENCHANTMENT, Rel::Any),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: l,
            op,
            arg: u64::from(arg),
            p: size,
            t: size,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: types,
                ctl,
                other: false,
                attached: false,
            },
        })
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("emit");
}

fn obj(g: &St, slot: usize) -> u32 {
    slot as u32 | (u32::from(g.slots[slot].incarnation) << 16)
}

/// Every slot's `chars` entry, its history (`gen`, `changed`) aside.
fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).unwrap_or(ChEntry::ZERO);
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// One object moved between the battlefield and its owner's graveyard or
/// hand, tapped, given a counter, or under another seat's control.
fn step(rng: &mut Xoshiro256, g: &mut St, d: &mut Dv, used: usize) {
    let si = rng.below(used as u32) as usize;
    let owner = usize::from(g.slots[si].owner());
    let field = zone::battlefield(N);
    let to = [field, zone::graveyard(owner), zone::hand(owner)][rng.below(3) as usize];
    let seat = rng.below(2) as u8;
    let ev = match rng.below(6) {
        0..=2 if g.slots[si].zone != to => {
            Event::zone_move(0, obj(g, si), pack_dest(to, Pos::Top), Cause::Effect)
        }
        3 if g.slots[si].zone == field => Event::new(K::Tap, 0).with_a(obj(g, si)),
        4 if g.slots[si].zone == field => Event::new(K::AddCounters, 0)
            .with_seat(gx_state::event::SEAT_NONE)
            .with_a(obj(g, si))
            .with_c(1 | (1 << 8)),
        5 if g.slots[si].zone == field => Event::new(K::ControlChange, 0)
            .with_a(obj(g, si))
            .with_seat(seat),
        _ => return,
    };
    em(g, d, ev, &[]);
}

#[test]
fn a_dependency_pair_walks_what_entries_reach_and_matches_a_rebuild() {
    let mut rng = Xoshiro256::from_seed(0x0613_08a0);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let (mut live, mut narrow) = (0, 0);
    // Slots below `used` move; a library card lies above them.
    let used = 12;
    for game in 0..24 {
        *g = St::EMPTY;
        *d = Dv::ZERO;
        g.header.seat_fields[0] = N as u8;
        for si in 0..=used {
            let seat = rng.below(2) as u8;
            let (card, to) = match si {
                0..=2 => (MAKER + si as u16, zone::battlefield(N)),
                _ if si == used => (PLAIN, zone::library(0)),
                _ => (
                    PLAIN + rng.below(4) as u16,
                    [zone::battlefield(N), zone::graveyard(usize::from(seat))][si % 2],
                ),
            };
            let ev = Event::zone_move(0, si as u32, pack_dest(to, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | (u32::from(seat) << 24));
            em(&mut g, &mut d, ev, &[]);
        }
        derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("first pull");
        for _ in 0..40 {
            step(&mut rng, &mut g, &mut d, used);
            derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Ce).expect("ce");
            let pair = pair_live(&d);
            let pull = derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("chars");
            if let Pull::Refreshed { entries, .. } = pull
                && pair
            {
                live += 1;
                narrow += usize::from(entries as usize <= used);
            }
            *full = Dv::ZERO;
            derive::pull(&*g, &mut *full, &Prog, &mut *x, ViewId::Chars).expect("rebuild");
            for si in 0..S {
                assert_eq!(entry(&d, si), entry(&full, si), "game {game} slot {si}");
            }
        }
    }
    println!("under a live pair: {narrow} of {live} refreshes left the library out");
    assert!(live > 200, "refreshes under a live pair: {live}");
    assert!(2 * narrow > live, "{narrow} of {live}");
}
