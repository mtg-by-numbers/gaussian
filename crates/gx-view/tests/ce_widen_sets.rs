//! `ce` header `FULL_WALK_ANY` bit, `REACH_SRC` source bitmap, and differential
//! equivalence of `chars::seed::widen` against the entry-loop oracle
//! (#536 row 2; 06 "Incremental behaviour", "Header bits").

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::facet;
use gx_state::event::{DerivedRegions, Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeEntry, CeRecord};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer, zone_bit};
use gx_view::chars::{self, SLOT_INPUTS, ch_flag};
use gx_view::derive::{self, Buffer, Facts, Pull, Source, ViewId};

/// `ce_orders` header offsets and bits (06 "Incremental behaviour", "Header bits").
const COUNT_AT: usize = 0;
const FLAGS_AT: usize = 2;
const SPECIAL_AT: usize = 8;
const DELTA_AT: usize = 16;
const ADDED_AT: usize = DELTA_AT + S / 8;
const REACH_SRC_AT: usize = DELTA_AT + S / 4;

const FLAG_WIDE: u16 = 2;
const SP_REMOVE_ALL: u32 = 1;
const SP_CONTROL_ENTRY: u32 = 8;
const SP_TYPES_REACHED: u32 = 128;
const SP_FULL_WALK_ANY: u32 = 1 << 17;

/// Invented card ids (no card-type words in names).
const CARD_PLAIN: u16 = 1; // 2/2, no statics
const CARD_BANNER: u16 = 2; // 2/2, static: creatures you control get +1/+1 (scope NONE, !CDA)
const CARD_SWARM: u16 = 3; // 2/2, static: ModPtCount (+1/+1 per creature you control, FULL_WALK)
const CARD_STAR: u16 = 4; // 0/0, CDA: SetPt 4/4 in all zones (scope NONE, CDA)
const CARD_TETHER: u16 = 5; // Aura, static: you control enchanted permanent (L2 Control)
const CARD_HUSH: u16 = 6; // 2/2, static: creatures lose all abilities (L6 RemoveAll)
const CARD_COUNT_CDA: u16 = 7; // 0/0, CDA: SetPtCount (FULL_WALK + CDA)

/// Resolution routines for `CeRecord`s (scoped to ObjRef or locked set).
const ROUTINE_PUMP_REC: u16 = 100; // L7C +1/+1
const ROUTINE_CTL_REC: u16 = 101; // L2 Op::Control

const fn st1(routine: u16, zones: u8) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones,
    }]
}

const fn mk_part(layer: u8, op: Op, arg: u64, p: i16, t: i16, cda: bool, filter: Filter) -> Part {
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

const YOU_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: false,
    attached: false,
};

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const S_BANNER: [Static; 1] = st1(2, 0);
const S_SWARM: [Static; 1] = st1(3, 0);
const S_STAR: [Static; 1] = st1(4, zone_bit::ALL);
const S_TETHER: [Static; 1] = st1(5, 0);
const S_HUSH: [Static; 1] = st1(6, 0);
const S_COUNT_CDA: [Static; 1] = st1(7, zone_bit::ALL);

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        if card == CARD_TETHER {
            return Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            };
        }
        let (power, toughness) = if matches!(card, CARD_STAR | CARD_COUNT_CDA) {
            (0, 0)
        } else {
            (2, 2)
        };
        Face {
            types: CREATURE,
            power,
            toughness,
            name,
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_BANNER => &S_BANNER,
            CARD_SWARM => &S_SWARM,
            CARD_STAR => &S_STAR,
            CARD_TETHER => &S_TETHER,
            CARD_HUSH => &S_HUSH,
            CARD_COUNT_CDA => &S_COUNT_CDA,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let count_arg = u64::from(CREATURE) | (1u64 << 16);
        Some(match routine {
            2 => mk_part(layer::L7C, Op::ModPt, 0, 1, 1, false, YOU_CREATURES),
            3 => mk_part(
                layer::L7C,
                Op::ModPtCount,
                count_arg,
                1,
                1,
                false,
                Filter::SELF,
            ),
            4 => mk_part(layer::L7A, Op::SetPt, 0, 4, 4, true, Filter::SELF),
            5 => mk_part(
                layer::L2,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                false,
                Filter::ATTACHED,
            ),
            6 => mk_part(layer::L6, Op::RemoveAll, 0, 0, 0, false, ALL_CREATURES),
            7 => mk_part(
                layer::L7A,
                Op::SetPtCount,
                count_arg,
                1,
                1,
                true,
                Filter::SELF,
            ),
            ROUTINE_PUMP_REC => mk_part(layer::L7C, Op::ModPt, 0, 1, 1, false, ALL_CREATURES),
            ROUTINE_CTL_REC => mk_part(
                layer::L2,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                false,
                ALL_CREATURES,
            ),
            _ => return None,
        })
    }
}

fn special_word(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

fn reach_src_has(d: &Dv, si: usize) -> bool {
    d.ce_orders[REACH_SRC_AT + si / 8] & (1 << (si % 8)) != 0
}

fn reach_src_slots(d: &Dv) -> [bool; S] {
    let mut out = [false; S];
    for (si, b) in out.iter_mut().enumerate() {
        *b = reach_src_has(d, si);
    }
    out
}

fn expected_reach_src(d: &Dv) -> [bool; S] {
    let mut out = [false; S];
    for e in gx_view::ce::entries(&d.view()) {
        if e.scope == ce_scope::NONE && e.flags & gx_view::ce::flag::CDA == 0 {
            out[e.src as u16 as usize] = true;
        }
    }
    out
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("emit");
}

fn create_in(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8, to: u8) -> u32 {
    let ev = Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
        .with_b(u32::from(card) | (u32::from(seat) << 24));
    em(g, d, ev, &[]);
    let inc = g.slots[slot as usize].incarnation;
    u32::from(slot as u16) | (u32::from(inc) << 16)
}

fn create_bf(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    create_in(g, d, slot, card, seat, zone::battlefield(N))
}

fn move_to_gy(g: &mut St, d: &mut Dv, obj: u32, owner: u8) {
    let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
    em(g, d, Event::zone_move(0, obj, to, Cause::Destroy), &[]);
}

fn attach_to(g: &mut St, d: &mut Dv, aura: u32, host: u32) {
    em(
        g,
        d,
        Event::new(K::Attach, 0).with_a(aura).with_b(host),
        &[],
    );
}

fn control_change(g: &mut St, d: &mut Dv, obj: u32, seat: u8) {
    em(
        g,
        d,
        Event::new(K::ControlChange, 0).with_a(obj).with_seat(seat),
        &[],
    );
}

fn add_record(g: &mut St, d: &mut Dv, src: u32, scope: u32, routine: u16, ctl: u8) {
    let mut rec = CeRecord::ZERO;
    rec.src = src;
    rec.scope = scope;
    rec.routine = routine;
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    em(g, d, Event::new(K::CeAdd, 0), &words);
}

/// The answers `chars::seed::widen` gives (06 "Incremental behaviour"): every slot, the
/// slots entries reach (a live removal), the battlefield and counted sources, or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reach {
    None,
    Battlefield,
    Reached,
    All,
}

/// The entry loop of `chars::seed::widen`, written out again (seed.rs).
fn widen_oracle(g: &St, d: &mut Dv, prog: &dyn Program) -> Reach {
    let facts = g.facts();
    let parts = d.parts();
    let orders: &[u8] = &*parts.ce_orders;
    let ents: &[u8] = &*parts.ce_entries;
    let dr = &parts.dr;

    let special = u32::from_le_bytes([
        orders[SPECIAL_AT],
        orders[SPECIAL_AT + 1],
        orders[SPECIAL_AT + 2],
        orders[SPECIAL_AT + 3],
    ]);
    if special & SP_TYPES_REACHED != 0 {
        return Reach::All;
    }
    let control_any = special & SP_CONTROL_ENTRY != 0;
    if control_any && (0..facts.n).any(|seat| dr.dirty_seat(seat) & facet::SEAT_STATUS != 0) {
        return Reach::All;
    }
    let count = u16::from_le_bytes([orders[COUNT_AT], orders[COUNT_AT + 1]]) as usize;
    let mut dirty_reach = false;
    let mut full_walk = false;
    for i in 0..count {
        let at = CeEntry::SIZE * i;
        let e = gx_view::ce::entry_from_bytes(&ents[at..at + CeEntry::SIZE]);
        let src = e.src as u16 as usize;
        let src_dirty = dr.dirty_slot(src) & SLOT_INPUTS != 0;
        if control_any
            && e.layer == layer::L2
            && gx_view::ce::part_of(prog, e.routine, e.part).map(|p| p.op) == Some(Op::Control)
            && (src_dirty || oracle_scope_dirty(&facts, dr, e.scope))
        {
            return Reach::All;
        }
        // A counted size widens R to the battlefield and its own source, not
        // to every slot (CR 604.3).
        if e.flags & gx_view::ce::flag::FULL_WALK != 0 {
            full_walk = true;
            continue;
        }
        if src_dirty && e.scope == ce_scope::NONE && e.flags & gx_view::ce::flag::CDA == 0 {
            let added = orders[ADDED_AT + src / 8] & (1 << (src % 8)) != 0;
            if !added && oracle_controller_moved(&facts, parts.chars, src) {
                return Reach::All;
            }
            dirty_reach = true;
        }
    }
    if dirty_reach && control_any {
        return Reach::All;
    }
    if special & SP_REMOVE_ALL != 0 {
        return Reach::Reached;
    }
    if full_walk {
        Reach::Battlefield
    } else {
        Reach::None
    }
}

fn oracle_scope_dirty(f: &Facts<'_>, dr: &DerivedRegions<'_>, scope: u32) -> bool {
    let dirty = |o: usize| dr.dirty_slot(o) & SLOT_INPUTS != 0;
    if let Some(set) = ce_scope::set(scope) {
        let w = S / 32;
        let words = f.locked.get(set * w..(set + 1) * w).unwrap_or(&[]);
        for (k, &word) in words.iter().enumerate() {
            let mut m = word;
            while m != 0 {
                let b = m.trailing_zeros() as usize;
                m &= m - 1;
                if dirty(32 * k + b) {
                    return true;
                }
            }
        }
        return false;
    }
    scope != ce_scope::NONE && f.resolve(scope).is_some_and(dirty)
}

fn oracle_controller_moved(f: &Facts<'_>, chars_bytes: &[u8], src: usize) -> bool {
    let Some(slot) = f.slots.get(src) else {
        return true;
    };
    let base_ctl = match slot.ctl_base & 0xF {
        0 => slot.controller(),
        b => b - 1,
    };
    let at = gx_state::store::d06_layers::ChEntry::SIZE * src;
    let old = chars::from_bytes(&chars_bytes[at..at + gx_state::store::d06_layers::ChEntry::SIZE]);
    old.controller() != base_ctl || old.flags & ch_flag::LOST_ALL != 0
}

#[test]
fn full_walk_any_bit_tracks_full_walk_entries() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = N as u8;

    create_bf(&mut g, &mut d, 0, CARD_PLAIN, 0);
    create_bf(&mut g, &mut d, 1, CARD_BANNER, 0);
    let armed = gx_alloc::check::arm();

    // No full-walk entry: bit clear.
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull");
    assert_eq!(
        special_word(&d) & SP_FULL_WALK_ANY,
        0,
        "no full-walk entry -> FULL_WALK_ANY clear"
    );

    // Add one full-walk static: bit set.
    let fw = create_bf(&mut g, &mut d, 2, CARD_SWARM, 0);
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull");
    assert_ne!(
        special_word(&d) & SP_FULL_WALK_ANY,
        0,
        "one full-walk entry -> FULL_WALK_ANY set"
    );

    // Remove the full-walk entry's source: rebuild clears the bit.
    move_to_gy(&mut g, &mut d, fw, 0);
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull");
    assert_eq!(
        special_word(&d) & SP_FULL_WALK_ANY,
        0,
        "full-walk source left -> FULL_WALK_ANY cleared"
    );

    // Also verify a full-walk CDA sets and clears it.
    let cda_fw = create_bf(&mut g, &mut d, 3, CARD_COUNT_CDA, 0);
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull");
    assert_ne!(
        special_word(&d) & SP_FULL_WALK_ANY,
        0,
        "full-walk CDA -> FULL_WALK_ANY set"
    );
    move_to_gy(&mut g, &mut d, cda_fw, 0);
    // CDA functions in all zones (zone_bit::ALL), so still live in graveyard.
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull");
    assert_ne!(
        special_word(&d) & SP_FULL_WALK_ANY,
        0,
        "zone_bit::ALL full-walk CDA still live in graveyard"
    );

    assert_eq!(armed.disarm(), 0);
}

#[test]
fn reach_src_set_matches_non_cda_none_scope_entries() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = N as u8;

    let c0 = create_bf(&mut g, &mut d, 0, CARD_PLAIN, 0);
    let _b1 = create_bf(&mut g, &mut d, 1, CARD_BANNER, 0);
    let _cda2 = create_bf(&mut g, &mut d, 2, CARD_STAR, 0);
    // Scoped resolution record sourced by slot 0 (scope != NONE -> excluded).
    add_record(&mut g, &mut d, c0, c0, ROUTINE_PUMP_REC, 0);

    let armed = gx_alloc::check::arm();

    // Full build: only slot 1 (CARD_BANNER) is scope NONE && !CDA.
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull full");
    assert_eq!(reach_src_slots(&d), expected_reach_src(&d));
    assert!(reach_src_has(&d, 1));
    assert!(!reach_src_has(&d, 0), "scoped record excluded");
    assert!(!reach_src_has(&d, 2), "CDA excluded");

    // Narrow build appending a new static entry at slot 4.
    let b4 = create_bf(&mut g, &mut d, 4, CARD_BANNER, 1);
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Ce).expect("pull ce narrow");
    let flags = u16::from_le_bytes([d.ce_orders[FLAGS_AT], d.ce_orders[FLAGS_AT + 1]]);
    assert_eq!(flags & FLAG_WIDE, 0, "adding a static is a narrow rebuild");
    assert_eq!(reach_src_slots(&d), expected_reach_src(&d));
    assert!(reach_src_has(&d, 1) && reach_src_has(&d, 4));
    // Pulling chars calls take_changed, which must NOT clear REACH_SRC.
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull chars");
    assert_eq!(
        reach_src_slots(&d),
        expected_reach_src(&d),
        "take_changed preserves REACH_SRC"
    );

    // Narrow removal of slot 4: bit 4 cleared, bit 1 kept.
    move_to_gy(&mut g, &mut d, b4, 1);
    derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull after removal");
    assert_eq!(reach_src_slots(&d), expected_reach_src(&d));
    assert!(reach_src_has(&d, 1));
    assert!(!reach_src_has(&d, 4));

    assert_eq!(armed.disarm(), 0);
}

#[test]
fn widen_matches_oracle_across_200_deterministic_states() {
    let mut rng = Xoshiro256::from_seed(0x536b_2026);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full_d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);

    let mut tested = 0usize;
    let mut saw_true = 0usize;
    let mut saw_false = 0usize;
    let mut saw_field = 0usize;
    let mut saw_reached = 0usize;
    let mut saw_fw = 0usize;
    let mut saw_ctl = 0usize;
    let mut saw_reach_moved = 0usize;
    let mut saw_reach_still = 0usize;
    let mut saw_added_skip = 0usize;
    let mut saw_cda_dirty = 0usize;

    let armed = gx_alloc::check::arm();

    let mut trial = 0u64;
    while tested < 200 {
        trial += 1;
        *g = St::EMPTY;
        *d = Dv::ZERO;
        g.header.seat_fields[0] = N as u8;

        let mut next = || rng.next_u64();
        let mut objs = [0u32; 10];
        let mut cards = [CARD_PLAIN; 10];

        // Choose a deterministic mix of cards on slots 0..9.
        let want_fw = next() % 6 == 0;
        let want_ctl = next() % 4 == 0;
        let want_hush = next() % 12 == 0;
        let want_cda = next() % 2 == 0;
        let n_banners = (next() % 4) as usize;

        for i in 0..10 {
            let seat = (next() % N as u64) as u8;
            let card = if i == 0 && want_fw {
                if next() % 2 == 0 {
                    CARD_SWARM
                } else {
                    CARD_COUNT_CDA
                }
            } else if i == 1 && want_ctl {
                CARD_TETHER
            } else if i == 2 && want_hush {
                CARD_HUSH
            } else if i == 3 && want_cda {
                CARD_STAR
            } else if i >= 4 && i < 4 + n_banners {
                CARD_BANNER
            } else {
                CARD_PLAIN
            };
            cards[i] = card;
            objs[i] = create_bf(&mut g, &mut d, i as u32, card, seat);
        }
        if want_ctl {
            let host = objs[8 + (next() % 2) as usize];
            attach_to(&mut g, &mut d, objs[1], host);
        }
        // Optional scoped resolution records.
        if next() % 3 == 0 {
            let routine = if next() % 4 == 0 {
                ROUTINE_CTL_REC
            } else {
                ROUTINE_PUMP_REC
            };
            let target = objs[(next() % 10) as usize];
            let src = objs[(next() % 10) as usize];
            add_record(
                &mut g,
                &mut d,
                src,
                target,
                routine,
                (next() % N as u64) as u8,
            );
        }
        // Slot 12 (the highest slot): clean sentinel in library(0).
        // Never dirtied, never in delta, never a layer-2 source.
        // So widen == true iff chars::refresh walks all `high` slots (13).
        let sentinel_slot = 12usize;
        create_in(
            &mut g,
            &mut d,
            sentinel_slot as u32,
            CARD_PLAIN,
            0,
            zone::library(0),
        );

        // Establish committed baseline state.
        derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("init pull");

        // Apply a mutation that keeps ce non-wide (narrow or quiet).
        let mode = next() % 7;
        match mode {
            0 => {
                // Move a random permanent's store controller via ControlChange.
                let k = (next() % 10) as usize;
                let cur = g.slots[k].controller();
                let to = (cur + 1) % N as u8;
                control_change(&mut g, &mut d, objs[k], to);
            }
            1 => {
                // Move a slot's base controller relative to committed chars
                // (exercises controller_moved(r, src) on REACH_SRC without CONTROL_ENTRY).
                let k = if n_banners > 0 && next() % 2 == 0 {
                    4 + (next() % n_banners as u64) as usize
                } else {
                    (next() % 10) as usize
                };
                let to = (g.slots[k].controller() + 1) % N as u8;
                g.slots[k].set_controller(to);
                g.slots[k].ctl_base &= 0xF0;
                let mut parts = d.parts();
                parts.dr.set_dirty_slot(k, facet::CONTROLLER);
                parts.dr.bump(facet::CONTROLLER);
            }
            2 => {
                // Counter change on a source or plain slot (dirty in SLOT_INPUTS, controller unchanged).
                let k = (next() % 10) as usize;
                let ev = Event::new(K::AddCounters, 0)
                    .with_seat(SEAT_NONE)
                    .with_a(objs[k])
                    .with_c(1 | (1 << 8));
                em(&mut g, &mut d, ev, &[]);
            }
            3 => {
                // Tap a random slot (status-only dirty in SLOT_INPUTS, controller unchanged).
                let k = (next() % 10) as usize;
                em(&mut g, &mut d, Event::new(K::Tap, 0).with_a(objs[k]), &[]);
            }
            4 => {
                // Narrow-add a new banner on slot 10 and move its base controller (tests added_src!).
                let _new_obj = create_bf(&mut g, &mut d, 10, CARD_BANNER, 0);
                g.slots[10].set_controller(1);
                let mut parts = d.parts();
                parts.dr.set_dirty_slot(10, facet::CONTROLLER);
                parts.dr.bump(facet::CONTROLLER);
            }
            5 => {
                // Dirty a seat's SEAT_STATUS (tests control_any + seat status).
                let seat = (next() % N as u64) as usize;
                let mut parts = d.parts();
                parts.dr.set_dirty_seat(seat, facet::SEAT_STATUS);
                parts.dr.bump(facet::SEAT_STATUS);
            }
            _ => {
                // Dirty multiple random slots (controller move + counter).
                let a = (next() % 10) as usize;
                let b = (next() % 10) as usize;
                let to = (g.slots[a].controller() + 1) % N as u8;
                control_change(&mut g, &mut d, objs[a], to);
                em(&mut g, &mut d, Event::new(K::Tap, 0).with_a(objs[b]), &[]);
            }
        }

        // Pull ce first so chars::pull refreshes only chars and reports exact |R|.
        derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Ce).expect("pull ce");
        let flags = u16::from_le_bytes([d.ce_orders[FLAGS_AT], d.ce_orders[FLAGS_AT + 1]]);
        if flags & FLAG_WIDE != 0 {
            continue;
        }
        // Ensure chars is actually stale (otherwise pull is Fresh and widen does not run).
        if derive::fresh_by_mask(&*d, ViewId::Chars) {
            continue;
        }

        let high = d.parts().dr.high();
        assert_eq!(high, sentinel_slot + 1);
        let oracle = widen_oracle(&g, &mut d, &Prog);

        // Track category coverage before chars::pull consumes dirty bits.
        let sp = special_word(&d);
        let ctl_any = sp & SP_CONTROL_ENTRY != 0;
        let fw_any =
            gx_view::ce::entries(&d.view()).any(|e| e.flags & gx_view::ce::flag::FULL_WALK != 0);
        if fw_any && sp & SP_REMOVE_ALL == 0 {
            saw_fw += 1;
        }
        if ctl_any {
            saw_ctl += 1;
        }
        if !ctl_any && !fw_any && sp & SP_REMOVE_ALL == 0 {
            if mode == 4 {
                saw_added_skip += 1;
            } else if oracle == Reach::All {
                saw_reach_moved += 1;
            } else if n_banners > 0 {
                saw_reach_still += 1;
            }
            if want_cda && matches!(mode, 0 | 1) {
                saw_cda_dirty += 1;
            }
        }

        let pull = derive::pull(&*g, &mut *d, &Prog, &mut *x, ViewId::Chars).expect("pull chars");
        // The sentinel slot in a library is never dirty and never in delta or
        // layer 2's sources, so a walk of every slot under `high` is `All`; a live removal
        // narrows it to what entries reach, a full-walk entry to the battlefield and sources.
        let actual_widen = match pull {
            Pull::Refreshed { views, entries } => {
                assert_eq!(views, ViewId::Chars.bit());
                if entries as usize == high {
                    Reach::All
                } else if sp & SP_REMOVE_ALL != 0 {
                    Reach::Reached
                } else if sp & SP_FULL_WALK_ANY != 0 {
                    Reach::Battlefield
                } else {
                    Reach::None
                }
            }
            Pull::Fresh => continue,
        };

        assert_eq!(
            actual_widen, oracle,
            "trial {trial} (mode={mode}, sp={sp:#x}, cards={cards:?}): widen mismatch"
        );
        match oracle {
            Reach::All => saw_true += 1,
            Reach::Battlefield => saw_field += 1,
            Reach::Reached => saw_reached += 1,
            Reach::None => saw_false += 1,
        }

        // Incremental chars and ce_orders must also match a full rebuild.
        *full_d = Dv::ZERO;
        derive::pull(&*g, &mut *full_d, &Prog, &mut *x, ViewId::Chars).expect("full pull");
        for si in 0..high {
            let mut a = chars::get(&d.view(), si).expect("inc");
            let mut b = chars::get(&full_d.view(), si).expect("full");
            (a.r#gen, a.changed, b.r#gen, b.changed) = (0, 0, 0, 0);
            assert_eq!(a, b, "trial {trial} slot {si} chars mismatch");
        }
        assert_eq!(
            d.ce_orders, full_d.ce_orders,
            "trial {trial} ce_orders mismatch"
        );

        tested += 1;
    }

    assert_eq!(armed.disarm(), 0);
    assert!(
        saw_true > 20,
        "expected >=20 widen=true cases, got {saw_true}"
    );
    assert!(
        saw_false > 20,
        "expected >=20 widen=false cases, got {saw_false}"
    );
    assert!(saw_fw > 0, "expected FULL_WALK cases");
    assert!(saw_reached > 0, "expected removal-of-abilities cases");
    assert!(saw_ctl > 0, "expected CONTROL_ENTRY cases");
    assert!(saw_reach_moved > 0, "expected reach controller-moved cases");
    assert!(
        saw_reach_still > 0,
        "expected reach controller-unchanged cases"
    );
    assert!(saw_added_skip > 0, "expected added_src skip cases");
    assert!(saw_cda_dirty > 0, "expected dirty CDA cases");
    assert!(
        saw_field > 20,
        "expected >=20 battlefield-reach cases, got {saw_field}"
    );
}
