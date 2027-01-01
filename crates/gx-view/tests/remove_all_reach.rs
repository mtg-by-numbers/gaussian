//! A live removal of abilities walks only the slots an entry can reach (06
//! "Incremental behaviour", `chars::seed::reached`; CR 613.1f, 613.6,
//! 611.3a): after each event of a seeded sequence, with a removal live on
//! the battlefield, from an Aura or from a resolved effect, the incremental
//! `chars` equals a refresh from zero, and a library slot nothing reaches is
//! never walked. The board holds what a removal reaches through: a lord, a
//! static that works from the graveyard, a characteristic-defining ability
//! that works in every zone (604.3), a static that reaches the cards of its
//! controller's graveyard, and a static whose own layer-4 change
//! has started before its source loses its abilities (613.6).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_prog::filter as pf;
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
/// Artifacts lose all abilities.
const HUSH_ARTIFACTS: u16 = 8;
/// Creature cards in your graveyard have flying.
const YARD_LORD: u16 = 9;
/// Creature cards in your graveyard are artifacts too.
const YARD_TYPE: u16 = 10;
/// Resolved effects: the objects in scope lose all abilities, get +3/+3, or
/// become artifacts too.
const ROUTINE_HUSH_ONE: u16 = 100;
const ROUTINE_PUMP: u16 = 101;
const ROUTINE_ARTIFACT: u16 = 102;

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
const S_HUSH_ARTIFACTS: [Static; 1] = st1(8, 0);
const S_YARD_LORD: [Static; 1] = st1(9, 0);
const S_YARD_TYPE: [Static; 1] = st1(10, 0);

/// "In a graveyard": the scope filter that names its zone (CR 611.3a).
fn in_a_graveyard() -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.clauses[0] = pf::Clause {
        mask: 0xff << pf::sig::ZONE,
        want: u128::from(zone_bit::GRAVEYARD) << pf::sig::ZONE,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

struct Prog {
    in_a_graveyard: pf::Filter,
}

impl Prog {
    fn new() -> Self {
        Self {
            in_a_graveyard: in_a_graveyard(),
        }
    }
}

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
            HUSH_ARTIFACTS => &S_HUSH_ARTIFACTS,
            YARD_LORD => &S_YARD_LORD,
            YARD_TYPE => &S_YARD_TYPE,
            _ => &[],
        }
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn side_flags(&self) -> u32 {
        gx_prog::side::flag(gx_prog::side::ZONE_SCOPE)
    }

    fn part_filter(&self, routine: u16, _part: u8) -> Option<&pf::Filter> {
        matches!(routine, 9 | 10).then_some(&self.in_a_graveyard)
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
            8 => part(
                layer::L6,
                Op::RemoveAll,
                0,
                (0, 0),
                false,
                Filter {
                    types_any: ARTIFACT,
                    ..CREATURES
                },
            ),
            9 => part(layer::L6, Op::AddKeywords, chars::kw::FLYING, (0, 0), false, YOURS),
            10 => part(layer::L4, Op::AddTypes, u64::from(ARTIFACT), (0, 0), false, YOURS),
            ROUTINE_HUSH_ONE => part(layer::L6, Op::RemoveAll, 0, (0, 0), false, CREATURES),
            ROUTINE_PUMP => part(layer::L7C, Op::ModPt, 0, (3, 3), false, CREATURES),
            ROUTINE_ARTIFACT => part(
                layer::L4,
                Op::AddTypes,
                u64::from(ARTIFACT),
                (0, 0),
                false,
                CREATURES,
            ),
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

/// Writes record row `k`: `routine` for the object `src`, or with `locked` for
/// those slots (below 16) as locked set `k`.
fn add_record(
    g: &mut St,
    d: &mut Dv,
    (k, routine): (u32, u16),
    (src, locked): (u32, Option<u16>),
    ctl: u8,
) {
    let mut rec = CeRecord::ZERO;
    rec.src = src;
    rec.scope = locked.map_or(src, |_| ce_scope::SET + k);
    rec.routine = routine;
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS + S / 16];
    record_to_words(&rec, &mut words);
    words[RECORD_WORDS] = locked.unwrap_or(0);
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
/// to another host, a resolved effect on one object or on a locked set, or the
/// end of one.
fn step(rng: &mut Xoshiro256, g: &mut St, d: &mut Dv, (used, records): (usize, &mut u32)) {
    let seat = rng.below(2) as u8;
    let any = rng.below(used as u32) as usize;
    let on_field = |g: &St, si: usize| g.slots[si].zone == zone::battlefield(N);
    match rng.below(9) {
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
            let routine = [ROUTINE_HUSH_ONE, ROUTINE_PUMP, ROUTINE_ARTIFACT][rng.below(3) as usize];
            let field = g.zone_slots(zone::battlefield(N));
            let all = field.iter().fold(0u16, |m, &si| m | 1 << si);
            let locked = (rng.below(2) == 0).then_some(all);
            add_record(g, d, (*records, routine), (obj(g, any), locked), seat);
            *records += 1;
        }
        8 if *records != 0 => {
            let k = rng.below(*records);
            if g.ce_free[0] & (1 << k) == 0 {
                em(g, d, Event::new(K::CeEnd, 0).with_c(k), &[]);
            }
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
    let prog = Prog::new();
    let mut x = Box::new(Scratch::ZERO);
    let (mut narrowed, mut walked_all, mut checked) = (0usize, 0usize, 0usize);
    let mut given = 0usize;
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
                8 => YARD_TYPE,
                _ => [PLAIN, LORD, SELF_TYPE, STAR, YARD_LORD][rng.below(5) as usize],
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
        derive::pull(&*g, &mut *d, &prog, &mut *x, ViewId::Chars).expect("first pull");
        let mut records = 0;
        for _ in 0..40 {
            step(&mut rng, &mut g, &mut d, (quiet, &mut records));
            derive::pull(&*g, &mut *d, &prog, &mut *x, ViewId::Ce).expect("ce");
            let live = gx_view::ce::has_remove_all(&d.view());
            let wide = d.ce_orders[2] & 2 != 0;
            let pull = derive::pull(&*g, &mut *d, &prog, &mut *x, ViewId::Chars).expect("chars");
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
            derive::pull(&*g, &mut *full, &prog, &mut *x, ViewId::Chars).expect("rebuild");
            for si in 0..S {
                assert_eq!(entry(&d, si), entry(&full, si), "game {game} slot {si}");
            }
            checked += 1;
            given += (0..quiet)
                .filter(|&si| (0..N).any(|p| g.slots[si].zone == zone::graveyard(p)))
                .filter(|&si| chars::keywords(&entry(&d, si)) & chars::kw::FLYING != 0)
                .count();
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert!(checked == 24 * 40);
    assert!(given > 50, "graveyard cards given flying: {given}");
    println!("under a live removal: {narrowed} narrow refreshes, {walked_all} of every slot");
    assert!(
        narrowed > 200,
        "narrow refreshes under a live removal: {narrowed}"
    );
}

/// A resolved effect that comes or goes while something removes abilities, and
/// one with a locked set that ends, walk no library slot (CR 611.2c, 613.1f):
/// the removal is told apart again for every slot an entry reaches, and the
/// members of the ended effect are named by their own change. An effect that
/// makes a lord an artifact, under "artifacts lose all abilities", still takes
/// the bonus from every creature of its side.
#[test]
fn a_resolved_effect_under_a_removal_walks_no_library() {
    let prog = Prog::new();
    let mut x = Box::new(Scratch::ZERO);
    for removal in [PLAIN, HUSH_ARTIFACTS] {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        g.header.seat_fields[0] = N as u8;
        let field = zone::battlefield(N);
        for (si, card) in [removal, LORD, PLAIN, PLAIN].into_iter().enumerate() {
            create_in(&mut g, &mut d, si, card, 0, field);
        }
        for si in 4..40 {
            create_in(&mut g, &mut d, si, PLAIN, 0, zone::library(0));
        }
        let mut look = |g: &St, d: &mut Dv, what: &str| {
            derive::pull(g, d, &prog, &mut *x, ViewId::Ce).expect(what);
            let pull = derive::pull(g, d, &prog, &mut *x, ViewId::Chars).expect(what);
            let mut full = Box::new(Dv::ZERO);
            derive::pull(g, &mut *full, &prog, &mut *x, ViewId::Chars).expect("rebuild");
            for si in 0..S {
                assert_eq!(entry(d, si), entry(&full, si), "{what}: slot {si}");
            }
            let Pull::Refreshed { entries, .. } = pull else {
                panic!("{what}: nothing walked");
            };
            (entries, entry(d, 2).power)
        };
        assert_eq!(look(&g, &mut d, "first"), (40, 3));
        let (lord, bear) = (obj(&g, 1), obj(&g, 2));
        let hushed = if removal == PLAIN { 6 } else { 5 };
        let steps: [(&str, Result<_, u32>, i16); 6] = [
            ("a pump", Ok((0, ROUTINE_PUMP, bear, None)), 6),
            (
                "an artifact",
                Ok((1, ROUTINE_ARTIFACT, lord, None)),
                hushed,
            ),
            ("a pump of two", Ok((2, ROUTINE_PUMP, bear, Some(0b1100))), hushed + 3),
            ("the end of the two", Err(2), hushed),
            ("the end of the artifact", Err(1), 6),
            ("the end of the pump", Err(0), 3),
        ];
        for (what, change, power) in steps {
            match change {
                Ok((k, routine, src, locked)) => {
                    add_record(&mut g, &mut d, (k, routine), (src, locked), 0);
                }
                Err(k) => em(&mut g, &mut d, Event::new(K::CeEnd, 0).with_c(k), &[]),
            }
            let (walked, got) = look(&g, &mut d, what);
            assert_eq!(got, power, "{what}");
            assert!(walked <= 4, "{what}: {walked} slots walked");
        }
    }
}
