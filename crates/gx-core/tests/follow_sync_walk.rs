//! `control::follow::sync` walk equivalence and `chars::controller_at` (CR
//! 613.1b, 108.4, 110.2; #483).
//!
//! Verifies:
//! 1. Four-seat world with 30 battlefield permanents and a live layer-2 control
//!    entry runs `follow::sync` with zero `ControlChange` rows and zero
//!    allocations when nothing changed.
//! 2. On three boards with scrambled battlefield segment order and interspersed
//!    non-battlefield/freed slots (one change, three changes, and more than
//!    `ROWS = 32` changes), `follow::sync` emits the exact same `ControlChange`
//!    rows in the exact same order and batches as the original `0..slot_high`
//!    gather oracle, producing a byte-equal store with zero allocations.
//! 3. `gx_view::chars::controller_at` agrees with `gx_view::chars::get(..).map(|e| e.controller())`
//!    for every slot of a randomised `ChEntry` table, past-the-end slots, and
//!    truncated backing slices.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::follow;
use gx_core::control::{Ctx, Env, StepError, StoreRng};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal};
use gx_state::rng::{ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{Buffer, View, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const STUB_CREATURE: u16 = 10;
const RT_STEAL: u16 = 7;
const ORACLE_ROWS: usize = 32;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card != STUB_CREATURE {
            return Face::default();
        }
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == RT_STEAL && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

static BOOK: Book = Book;

#[derive(Clone)]
struct CaptureLog {
    rows: Vec<Event>,
}

impl CaptureLog {
    fn new() -> Self {
        Self {
            rows: Vec::with_capacity(2048),
        }
    }

    fn control_changes_since(&self, start: usize) -> Vec<(u32, u8, u16)> {
        self.rows[start..]
            .iter()
            .filter(|ev| ev.event_kind() == Some(K::ControlChange))
            .map(|ev| (ev.a, ev.seat(), ev.batch))
            .collect()
    }
}

impl FullLog for CaptureLog {
    fn append(&mut self, ev: &Event) {
        if self.rows.len() < self.rows.capacity() {
            self.rows.push(*ev);
        }
    }

    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }

    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }

    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: CaptureLog,
    next_slot: u16,
    next_ce: u32,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: CaptureLog::new(),
            next_slot: 0,
            next_ce: 0,
        }
    }

    fn clone_state(&self) -> Self {
        Self {
            g: Box::new(*self.g),
            d: Box::new(*self.d),
            x: Box::new(Scratch::ZERO),
            log: CaptureLog::new(),
            next_slot: self.next_slot,
            next_ce: self.next_ce,
        }
    }

    fn put(&mut self, card: u16, owner: u8, to: u8, pos: Pos) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(to, pos), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[])
            .expect("create")
    }

    fn steal(&mut self, target: ObjRef, new_ctl: u8) {
        let k = self.next_ce;
        self.next_ce += 1;
        let mut rec = CeRecord {
            src: target.to_u32(),
            scope: target.to_u32(),
            routine: RT_STEAL,
            layer: layer::L2,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        rec.set_controller(new_ctl);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut words));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &words)
            .expect("ce add");
    }

    fn sync(&mut self) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        follow::sync(&mut cx).expect("follow sync");
    }

    fn sync_oracle(&mut self) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        );
        oracle_sync(&mut cx).expect("oracle sync");
    }
}

/// Copy of the original `follow::sync` + `gather` (`0..slot_high`, decoding
/// `chars::get`) kept as the behavioural oracle for order and batching.
fn oracle_sync<J: Journal, L: FullLog + ?Sized, G: gx_core::control::GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    cx.pull(ViewId::Ce)?;
    if !gx_view::ce::controls(&cx.d.view()) {
        return Ok(());
    }
    loop {
        cx.pull(ViewId::Chars)?;
        let mut rows = [(0u32, 0u8); ORACLE_ROWS];
        let n = oracle_gather(cx, &mut rows);
        let Some(found) = rows.get(..n).filter(|r| !r.is_empty()) else {
            return Ok(());
        };
        let b = cx.batch()?;
        for &(obj, seat) in found {
            let ev = Event::new(K::ControlChange, b).with_a(obj).with_seat(seat);
            cx.emit_with(&ev, &[])?;
        }
        if n < ORACLE_ROWS {
            return Ok(());
        }
    }
}

fn oracle_gather<
    J: Journal,
    L: FullLog + ?Sized,
    G: gx_core::control::GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut [(u32, u8); ORACLE_ROWS],
) -> usize {
    let bf = zone::battlefield(cx.layout_seats());
    let view = cx.d.view();
    let r = cx.g.regions();
    let hi = usize::from(r.header.slot_high);
    let mut n = 0;
    for (si, s) in r.slots.iter().enumerate().take(hi) {
        if s.zone != bf {
            continue;
        }
        let Some(ctl) = gx_view::chars::get(&view, si).map(|e| e.controller()) else {
            continue;
        };
        if ctl == s.controller() {
            continue;
        }
        let obj = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        let Some(row) = rows.get_mut(n) else {
            break;
        };
        *row = (obj.to_u32(), ctl);
        n += 1;
    }
    n
}

/// Populates a four-seat board with `bf_count` battlefield permanents inserted
/// in non-ascending segment order, interspersed with non-battlefield slots so
/// `slot_high` is well above `bf_count` and the battlefield segment is scrambled.
fn build_board(bf_count: usize) -> (World, Vec<ObjRef>) {
    let mut w = World::new();
    let bf = zone::battlefield(n4::N);
    let mut perms = Vec::with_capacity(bf_count);
    for i in 0..bf_count {
        let owner = (i % 4) as u8;
        // Intersperse non-battlefield objects so slots have gaps before and between permanents.
        let _lib = w.put(
            STUB_CREATURE,
            owner,
            zone::library(owner as usize),
            Pos::Top,
        );
        let _gy = w.put(
            STUB_CREATURE,
            owner,
            zone::graveyard(owner as usize),
            Pos::Bottom,
        );
        // Mix Top, Bottom, and FromTop so the battlefield segment order is scrambled.
        let pos = match i % 3 {
            0 => Pos::Top,
            1 => Pos::FromTop((i / 3) as u16),
            _ => Pos::Bottom,
        };
        let p = w.put(STUB_CREATURE, owner, bf, pos);
        perms.push(p);
    }
    // Confirm the battlefield segment is genuinely not sorted in ascending slot order.
    let idx = zone::header_index(n4::N);
    let seg = zone::segment(&w.g.order, &w.g.zones, &idx, bf);
    assert_eq!(seg.len(), bf_count);
    assert!(
        seg.windows(2).any(|win| win[0] > win[1]),
        "battlefield segment must be out of ascending slot order"
    );
    (w, perms)
}

#[test]
fn steady_state_sync_with_live_control_effect_emits_nothing_and_allocates_zero() {
    let (mut w, perms) = build_board(30);
    // Add a live layer-2 control entry on one permanent and settle it once.
    let target = perms[17];
    let owner = w.g.slots[usize::from(target.slot)].controller();
    w.steal(target, (owner + 1) % 4);
    w.sync();
    assert_eq!(
        w.g.slots[usize::from(target.slot)].controller(),
        (owner + 1) % 4
    );

    // Steady-state sync with nothing changed: 0 ControlChange rows, 0 allocations.
    let before = w.log.rows.len();
    let armed = gx_alloc::check::arm();
    w.sync();
    assert_eq!(armed.disarm(), 0, "steady-state follow::sync allocated");
    assert!(
        w.log.control_changes_since(before).is_empty(),
        "no ControlChange expected when already synced"
    );
}

fn assert_matches_oracle(w: &World, expected_changes: usize) {
    let mut actual = w.clone_state();
    let mut oracle = w.clone_state();

    let armed = gx_alloc::check::arm();
    actual.sync();
    assert_eq!(armed.disarm(), 0, "follow::sync allocated");

    oracle.sync_oracle();

    let got = actual.log.control_changes_since(0);
    let want = oracle.log.control_changes_since(0);
    assert_eq!(got.len(), expected_changes, "ControlChange count");
    assert_eq!(
        got, want,
        "emitted ControlChange rows (obj, seat, batch) must match the old gather order"
    );
    assert!(
        *actual.g == *oracle.g,
        "post-sync store must be byte-equal to the oracle"
    );
}

#[test]
fn follow_sync_matches_oracle_on_one_three_and_more_than_rows_changes() {
    // 1. One change on a 30-permanent board.
    {
        let (mut w, perms) = build_board(30);
        let p = perms[14];
        let ctl = (w.g.slots[usize::from(p.slot)].controller() + 1) % 4;
        w.steal(p, ctl);
        assert_matches_oracle(&w, 1);
    }

    // 2. Three changes on a 30-permanent board, added in descending slot order.
    {
        let (mut w, perms) = build_board(30);
        for &idx in &[27usize, 11, 2] {
            let p = perms[idx];
            let ctl = (w.g.slots[usize::from(p.slot)].controller() + 2) % 4;
            w.steal(p, ctl);
        }
        assert_matches_oracle(&w, 3);
    }

    // 3. More than ROWS (32) changes: 45 permanents all changing hands across
    //    two gather passes, with scrambled battlefield segment order.
    {
        let (mut w, perms) = build_board(45);
        for (i, &p) in perms.iter().enumerate().rev() {
            let owner = w.g.slots[usize::from(p.slot)].controller();
            let ctl = (owner + 1 + (i % 3) as u8) % 4;
            w.steal(p, ctl);
        }
        assert_matches_oracle(&w, 45);
    }
}

#[test]
fn controller_at_matches_get_controller_on_randomised_table() {
    let mut d = Box::new(Dv::ZERO);
    let mut rng = Xoshiro256::from_seed(0x483_c0de_cafe);
    for chunk in d.chars.as_chunks_mut::<8>().0 {
        *chunk = rng.next_u64().to_le_bytes();
    }
    let view = d.view();
    for slot in 0..view.s + 8 {
        assert_eq!(
            gx_view::chars::controller_at(&view, slot),
            gx_view::chars::get(&view, slot).map(|e| e.controller()),
            "slot {slot}"
        );
    }

    // Truncated backing buffer edge cases: shorter than one full ChEntry.
    let truncated = View {
        chars: &d.chars[..ChEntry::SIZE - 1],
        ..view
    };
    for slot in 0..4 {
        assert_eq!(
            gx_view::chars::controller_at(&truncated, slot),
            gx_view::chars::get(&truncated, slot).map(|e| e.controller()),
            "truncated slot {slot}"
        );
    }
}

/// #1457 item 10 (CR 613.1b): `follow::sync` must iterate to a fixed point
/// even when the first `ControlChange` batch has fewer than `ROWS` (32) rows.
/// Three Layer-2 control statics form a chain (`A` controls artifacts (`B`),
/// `B` controls lands (`C`), a control Aura gives `A` to seat 1, and a newer
/// static gives summoning-sick creatures to seat 2): batch 1 moves `A`/`B`/`C`
/// to seat 1 and marks `A` summoning-sick (CR 302.6), which activates the
/// seat-2 static in batch 2 so `A`, `B` and `C` all settle at seat 2 in one
/// `follow::sync` call.
#[test]
fn sync_reaches_a_fixed_point_on_a_chained_control_change() {
    use gx_compile::layout::types::{ARTIFACT, ENCHANTMENT, LAND};
    use gx_prog::filter::{Clause, Filter as ProgFilter, patch, sig as pf_sig};
    use gx_state::zone::status;
    use gx_view::ce::part::{Rel, attach};

    const CARD_A: u16 = 20;
    const CARD_B: u16 = 21;
    const CARD_C: u16 = 22;
    const CARD_STEAL_AURA: u16 = 23;
    const CARD_STEAL_SICK: u16 = 24;

    const S_A: [Static; 1] = [Static {
        routine: 20,
        parts: 1,
        zones: 0,
    }];
    const S_B: [Static; 1] = [Static {
        routine: 21,
        parts: 1,
        zones: 0,
    }];
    const S_STEAL_AURA: [Static; 1] = [Static {
        routine: 23,
        parts: 1,
        zones: 0,
    }];
    const S_STEAL_SICK: [Static; 1] = [Static {
        routine: 24,
        parts: 1,
        zones: 0,
    }];

    // `emblem::status_bits` maps `status::SICK` (`1 << 6`) to bit 10 of `sig::STATUS`.
    const SICK_BIT: u128 = ((status::SICK as u128) << 4) << pf_sig::STATUS;
    const PF_SICK: ProgFilter = ProgFilter {
        clauses: [
            Clause {
                mask: SICK_BIT,
                want: SICK_BIT,
                patch: patch::NONE,
            },
            Clause {
                mask: 0,
                want: 0,
                patch: patch::NONE,
            },
            Clause {
                mask: 0,
                want: 0,
                patch: patch::NONE,
            },
            Clause {
                mask: 0,
                want: 0,
                patch: patch::NONE,
            },
        ],
        n: 1,
        ..ProgFilter::ANY
    };

    struct ChainBook;
    impl Program for ChainBook {
        fn face(&self, card: u16, _face: u8) -> Face {
            let name = u32::from(card);
            match card {
                CARD_A => Face {
                    types: CREATURE,
                    power: 2,
                    toughness: 2,
                    name,
                    ..Face::default()
                },
                CARD_B => Face {
                    types: ARTIFACT,
                    name,
                    ..Face::default()
                },
                CARD_C => Face {
                    types: LAND,
                    name,
                    ..Face::default()
                },
                CARD_STEAL_AURA => Face {
                    types: ENCHANTMENT,
                    attach: attach::AURA,
                    enchant: CREATURE,
                    name,
                    ..Face::default()
                },
                CARD_STEAL_SICK => Face {
                    types: ENCHANTMENT,
                    name,
                    ..Face::default()
                },
                _ => Face::default(),
            }
        }
        fn statics(&self, card: u16, face: u8) -> &[Static] {
            if face != 0 {
                return &[];
            }
            match card {
                CARD_A => &S_A,
                CARD_B => &S_B,
                CARD_STEAL_AURA => &S_STEAL_AURA,
                CARD_STEAL_SICK => &S_STEAL_SICK,
                _ => &[],
            }
        }
        fn part(&self, routine: u16, part: u8) -> Option<Part> {
            if part != 0 {
                return None;
            }
            let ctl_part = |filter: Filter| Part {
                ext: 0,
                layer: layer::L2,
                op: Op::Control,
                arg: Part::EFFECT_CONTROLLER,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter,
            };
            match routine {
                20 => Some(ctl_part(Filter {
                    self_only: false,
                    types_any: ARTIFACT,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                })),
                21 => Some(ctl_part(Filter {
                    self_only: false,
                    types_any: LAND,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                })),
                23 => Some(ctl_part(Filter::ATTACHED)),
                24 => Some(ctl_part(Filter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                })),
                _ => None,
            }
        }
        fn has_part_filters(&self) -> bool {
            true
        }
        fn part_filter(&self, routine: u16, part: u8) -> Option<&ProgFilter> {
            (routine == 24 && part == 0).then_some(&PF_SICK)
        }
    }

    static CHAIN_BOOK: ChainBook = ChainBook;

    let mut w = World::new();
    let bf = zone::battlefield(n4::N);
    let a = w.put(CARD_A, 0, bf, Pos::Bottom);
    // Start `b` owned by seat 3 so `a` (seat 0) already changes `b`'s
    // controller, putting `b` behind `a` in CR 613.8a dependency order.
    let b = w.put(CARD_B, 3, bf, Pos::Bottom);
    let c = w.put(CARD_C, 0, bf, Pos::Bottom);
    let aura = w.put(CARD_STEAL_AURA, 1, bf, Pos::Bottom);
    let att = Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(a.to_u32());
    emit::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut w.log, &att, &[]).expect("attach");
    // Put `sick_stealer` after `Attach` so its timestamp is newer than `aura` (CR 613.7e).
    let _sick_stealer = w.put(CARD_STEAL_SICK, 2, bf, Pos::Bottom);
    // Turn 1: `ControlChange` marks the moved creature summoning-sick (CR 302.6).
    w.g.turn_plan.turn_no = 1;

    let armed = gx_alloc::check::arm();
    {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &CHAIN_BOOK, &mut *w.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        follow::sync(&mut cx).expect("follow sync");
    }
    assert_eq!(armed.disarm(), 0, "chained follow::sync allocated");

    // Re-pull `chars` and verify every slot's store controller matches its
    // layer-2 controller after the single `sync` call.
    gx_view::derive::pull(&*w.g, &mut *w.d, &CHAIN_BOOK, &mut *w.x, ViewId::Chars)
        .expect("chars pull");
    let view = w.d.view();
    for (name, obj) in [("A", a), ("B", b), ("C", c)] {
        let si = usize::from(obj.slot);
        let store_ctl = w.g.slots[si].controller();
        let l2_ctl = gx_view::chars::controller_at(&view, si).expect("chars controller");
        assert_eq!(
            store_ctl, l2_ctl,
            "CR 613.1b: slot {name} store controller must equal layer-2 controller after one sync"
        );
        assert_eq!(store_ctl, 2, "slot {name} must settle at seat 2");
    }
}
