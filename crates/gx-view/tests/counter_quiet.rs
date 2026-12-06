//! A counter event that is no hone counter leaves `ce` quiet (CR 122.1a: a
//! +1/+1 counter changes `chars`, not the effect list; only a hone counter,
//! CR 122.1j, is read by `ce`). The program counts the slots `ce` asks for
//! statics: a rebuild asks every slot, a quiet refresh none here. A hone
//! counter on an Equipment still rebuilds `ce`, once per count change, and the
//! count is the pump. A shield counter still re-lists `repl_index` (CR 122.1c).

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::CREATURE;
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::derive::{Buffer as _, ViewId, pull};
use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

const PREVENT: [ReplDef; 1] = [ReplDef {
    kind: EventKind::DamageDealt,
    zq: 0,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::PREVENTION,
    routine: routine::code(routine::PREVENT, routine::ALL),
    affected: filter::SELF,
    source: filter::ANY,
}];
const ANTHEM: [Static; 1] = [Static {
    routine: 6,
    parts: 1,
    zones: 0,
}];

/// Card 1 a 2/2 creature; card 2 a 2/2 with an anthem and a prevention entry.
struct Counting {
    statics: Cell<u64>,
    defs: Cell<u64>,
}

impl Program for Counting {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == 3 {
            return Face {
                types: gx_compile::layout::types::ARTIFACT,
                attach: gx_view::ce::part::attach::EQUIPMENT,
                name: 3,
                ..Face::default()
            };
        }
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        self.statics.set(self.statics.get() + 1);
        if card == 2 { &ANTHEM } else { &[] }
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        self.defs.set(self.defs.get() + 1);
        if card == 2 { &PREVENT } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let f = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::You,
            other: false,
            attached: false,
        };
        match (routine, i) {
            (6, 0) => Some(Part {
                ext: 0,
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: 1,
                t: 1,
                from_regs: false,
                cda: false,
                filter: f,
            }),
            (7, 0) => Some(Part {
                ext: 0,
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: 1,
                t: 1,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            _ => None,
        }
    }
}

fn em(g: &mut St, d: &mut Dv, ev: &Event, p: &[u16]) {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, p).expect("emit");
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, seat: u32) {
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    em(
        g,
        d,
        &Event::zone_move(0, slot, to, Cause::Create).with_b(card | seat << 24),
        &[],
    );
}

fn obj(g: &St, slot: usize) -> u32 {
    ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
    .to_u32()
}

/// Slots 0..20 vanilla creatures, slot 20 the source (anthem, prevention).
fn board() -> (Box<St>, Box<Dv>, Box<Scratch>, Counting) {
    let (mut g, mut d, x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    for s in 0..20 {
        create(&mut g, &mut d, s, 1, s % N as u32);
    }
    create(&mut g, &mut d, 20, 2, 0);
    (
        g,
        d,
        x,
        Counting {
            statics: Cell::new(0),
            defs: Cell::new(0),
        },
    )
}

fn pull_all(g: &St, d: &mut Dv, x: &mut Scratch, p: &Counting) {
    for v in [
        ViewId::Ce,
        ViewId::Chars,
        ViewId::TrigIndex,
        ViewId::ReplIndex,
        ViewId::SbaCand,
    ] {
        pull(g, d, p, x, v).expect("pull");
    }
}

/// Adds `kind` counters to `slot` (kind ids: `sba_cand::counter`).
fn add_counters(g: &mut St, d: &mut Dv, slot: usize, kind: u32) {
    let ev = Event::new(EventKind::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj(g, slot))
        .with_c(kind | 1 << 8);
    em(g, d, &ev, &[]);
}

/// A +1/+1 counter on a static's source rebuilds neither `ce` nor `repl_index`.
#[test]
fn a_plus_one_counter_on_a_source_is_quiet() {
    let (mut g, mut d, mut x, p) = board();
    pull_all(&g, &mut d, &mut x, &p);
    assert!(p.statics.get() > 20, "the first pull builds");
    let s0 = p.statics.get();
    add_counters(
        &mut g,
        &mut d,
        20,
        gx_view::sba_cand::counter::PLUS_ONE as u32,
    );
    pull_all(&g, &mut d, &mut x, &p);
    assert_eq!(
        p.statics.get() - s0,
        0,
        "ce rebuilt for a +1/+1 counter on a source"
    );
}

/// With a locked set live, a counter on an unrelated creature is quiet.
#[test]
fn a_counter_is_quiet_under_a_locked_set() {
    let (mut g, mut d, mut x, p) = board();
    let mut rec = CeRecord::ZERO;
    rec.src = obj(&g, 3);
    rec.scope = ce_scope::SET;
    rec.routine = 7;
    rec.set_controller(0);
    let mut words = [0u16; RECORD_WORDS + 2 * (S / 32)];
    assert!(record_to_words(&rec, &mut words));
    words[RECORD_WORDS] |= 1 << 5;
    em(
        &mut g,
        &mut d,
        &Event::new(EventKind::CeAdd, 0).with_c(0),
        &words,
    );
    pull_all(&g, &mut d, &mut x, &p);
    let s0 = p.statics.get();
    add_counters(
        &mut g,
        &mut d,
        9,
        gx_view::sba_cand::counter::PLUS_ONE as u32,
    );
    pull_all(&g, &mut d, &mut x, &p);
    assert_eq!(
        p.statics.get() - s0,
        0,
        "ce rebuilt for a counter under a locked set"
    );
}

/// A hone counter on an unattached Equipment-less source still decides by
/// `hone::here`; a counter that is not a hone one never does. A shield counter
/// on the source still re-lists `repl_index` (CR 122.1c).
#[test]
fn a_shield_counter_still_relists() {
    let (mut g, mut d, mut x, p) = board();
    pull_all(&g, &mut d, &mut x, &p);
    let d0 = p.defs.get();
    add_counters(
        &mut g,
        &mut d,
        20,
        gx_view::sba_cand::counter::SHIELD as u32,
    );
    pull_all(&g, &mut d, &mut x, &p);
    assert!(p.defs.get() > d0, "a shield counter must re-list");
}

/// CR 122.1j: each hone counter is +1/+0, and every count change rebuilds `ce`
/// (an Equipment with a hone counter is a source with no static).
#[test]
fn hone_counters_rebuild_ce_and_count() {
    let (mut g, mut d, mut x, p) = board();
    create(&mut g, &mut d, 21, 3, 0);
    let (e, h) = (obj(&g, 21), obj(&g, 1));
    em(
        &mut g,
        &mut d,
        &Event::new(EventKind::Attach, 0).with_a(e).with_b(h),
        &[],
    );
    let hone = gx_view::sba_cand::counter::HONE as u32;
    pull_all(&g, &mut d, &mut x, &p);
    let power = |d: &Dv| gx_view::chars::power(&d.view(), 1);
    assert_eq!(power(&d), Some(2));
    for n in 1..=3 {
        let s0 = p.statics.get();
        add_counters(&mut g, &mut d, 21, hone);
        pull_all(&g, &mut d, &mut x, &p);
        assert!(p.statics.get() > s0, "hone counter {n} rebuilds ce");
        assert_eq!(power(&d), Some(2 + n), "{n} hone counters");
    }
    assert_eq!(power(&d), Some(5));
    // Removing one is not seen by `hone::here` of the last build alone: the
    // slot still carries hones, and the entry's value changes.
    let rm = Event::new(EventKind::RemoveCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj(&g, 21))
        .with_c(hone | 1 << 8);
    em(&mut g, &mut d, &rm, &[]);
    pull_all(&g, &mut d, &mut x, &p);
    assert_eq!(power(&d), Some(4), "a removed hone counter");
    // The last ones go: the slot no longer carries one, but the last build's
    // entry does, so the source's counter change rebuilds.
    let rm = Event::new(EventKind::RemoveCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj(&g, 21))
        .with_c(hone | 2 << 8);
    em(&mut g, &mut d, &rm, &[]);
    pull_all(&g, &mut d, &mut x, &p);
    assert_eq!(power(&d), Some(2), "the last hone counters removed");
}

/// `may_hear` (no refresh) never answers without a finality counter's
/// `ZoneMove` entry (CR 122.1h) when the counter was put on a creature after
/// the last build, whether `chars` has taken the counter bit yet or not.
#[test]
fn may_hear_sees_a_new_rule_counter() {
    let fin = u32::from(gx_view::sba_cand::counter::FINALITY);
    for chars_first in [false, true] {
        let (mut g, mut d, mut x, p) = board();
        pull_all(&g, &mut d, &mut x, &p);
        let zm = EventKind::ZoneMove.mask();
        let before = gx_view::repl_index::may_hear(&*g, &mut *d, &p);
        assert_eq!(before.map(|k| k & zm), Some(0), "no ZoneMove entry yet");
        add_counters(&mut g, &mut d, 5, fin);
        if chars_first {
            pull(&*g, &mut *d, &p, &mut *x, ViewId::Chars).expect("pull");
        }
        let kinds = gx_view::repl_index::may_hear(&*g, &mut *d, &p);
        assert!(
            kinds.is_none_or(|k| k & zm != 0),
            "chars first {chars_first}: may_hear left out the finality entry"
        );
        // The refresh lists it.
        pull(&*g, &mut *d, &p, &mut *x, ViewId::ReplIndex).expect("pull");
        let idx = gx_view::repl_index::read(&*d).expect("built");
        assert!(idx.kinds() & zm != 0, "the finality entry is listed");
    }
}
