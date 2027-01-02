//! `repl_index`'s per-seat can't-lose mask byte (07 "Data"; CR 104.3a,
//! 704.5a): the byte sits after `zq`, every refresh form writes the same
//! value, and the value never says a seat is protected when the index's
//! entries would not drop that seat's loss. The engine calls allocate
//! nothing.

gx_alloc::install!();

use gx_state::event::emit::EmitDerived;
use gx_state::event::{Event, EventKind, facet};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::NoProgram;
use gx_view::repl_index::{self, Layout, class, filter, flags, qual, routine, stub};

#[cfg(debug_assertions)]
static FORM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

type St = n4::Store;
type Dv = n4::Derived;
type Sc = gx_state::scratch::n4::Scratch;

const SLOTS: [u16; 8] = [
    stub::NOBODY_LOSES,
    stub::SELF_CANT_LOSE,
    stub::DROPS_ALL_LEAVES,
    stub::DIE_TO_EXILE,
    stub::NOT_DESTROYED,
    stub::OPPONENTS_CANT_LOSE,
    stub::CANT_TRANSFORM,
    stub::DRAW_TWO,
];

/// Emits `ev` into `g` with `d` as the derived buffer (no journal).
fn em(g: &mut St, d: &mut Dv, ev: Event) {
    gx_state::event::emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

/// Puts `card` on the battlefield at `slot` under `owner`, directly.
fn create(g: &mut St, d: &mut Dv, slot: u16, card: u16, owner: u8) {
    let ev = Event::zone_move(
        0,
        u32::from(slot),
        pack_dest(zone::battlefield(n4::N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(owner) << 24);
    em(g, d, ev);
    g.slots[usize::from(slot)].set_controller(owner);
}

fn pull<'a>(g: &St, d: &'a mut Dv, w: &mut Sc) -> repl_index::ReplIndex<'a> {
    repl_index::pull(g, d, &NoProgram, w).expect("pull")
}

fn mask(g: &St, d: &mut Dv, w: &mut Sc) -> u8 {
    pull(g, d, w).cant_lose()
}

fn all_seats() -> u8 {
    (1u8 << n4::N) - 1
}

/// Whether a definition is a "can't lose" drop of the shape the mask may
/// name: `SeatLeaves`, class `CANT`, `DROP 0`, no optional, source `ANY`,
/// qualifier `ANY` or `LOST`.
fn is_loss_drop(def: &repl_index::ReplDef) -> bool {
    def.kind == EventKind::SeatLeaves
        && def.class == class::CANT
        && def.routine == routine::code(routine::DROP, 0)
        && def.flags & flags::OPTIONAL == 0
        && def.source == filter::ANY
        && (def.qualifier == qual::ANY || def.qualifier == qual::LOST)
}

/// The seats the index's entries would drop a loss for: the test's oracle,
/// read from the stub table and the store, never from the mask.
fn dropped(g: &St) -> u8 {
    let all = all_seats();
    let bf = zone::battlefield(n4::N);
    let mut m = 0u8;
    for s in g.slots.iter() {
        if s.zone != bf || s.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 {
            continue;
        }
        let Some(card) = Some(s.card).filter(|&c| c >= stub::FIRST) else {
            continue;
        };
        let controller = s.controller();
        for def in stub::defs(card) {
            if !is_loss_drop(def) {
                continue;
            }
            m |= match def.affected {
                filter::ANY => all,
                filter::YOU => 1 << controller,
                filter::OPPONENT => all & !(1 << controller),
                _ => 0,
            };
        }
    }
    m
}

/// CR 104.3a: `Layout` takes the region with its mask byte and refuses the
/// old length; the byte comes out of the padding, so `Derived` does not grow.
#[test]
fn the_layout_takes_one_more_byte_from_the_padding() {
    gx_alloc::alone!();
    for (s, e, old, new, pad) in [
        (n4::S, n4::S / 4, 6_758, 6_759, 1),
        (n8::S, n8::S / 4, 13_498, 13_499, 5),
    ] {
        assert_eq!(gx_state::store::index_bytes(e, s), old);
        assert_eq!(gx_state::store::repl_index_bytes(e, s), new);
        assert_eq!(gx_state::store::pad_to(new, 8), pad);
        assert_eq!(new + pad, old.next_multiple_of(8));
        assert!(Layout::of(new, s).is_some(), "the region is a layout");
        assert!(Layout::of(old, s).is_none(), "the old length is refused");
    }
    assert_eq!(
        core::mem::size_of::<gx_state::store::Derived<4, 640>>(),
        105_016
    );
    assert_eq!(
        core::mem::size_of::<gx_state::store::Derived<8, 1_280>>(),
        209_656
    );
}

/// A program whose one routine row says that its player can't lose the game.
struct Given;

impl gx_view::ce::part::Program for Given {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<gx_view::ce::part::Part> {
        None
    }
    fn has_repl_routines(&self) -> bool {
        true
    }
    fn repl_routine_at(&self, _: u16, _: u16) -> Option<repl_index::ReplDef> {
        Some(repl_index::ReplDef {
            kind: EventKind::SeatLeaves,
            zq: 0,
            qualifier: qual::LOST,
            class: class::CANT,
            flags: 0,
            routine: routine::code(routine::DROP, 0),
            affected: filter::YOU,
            source: filter::ANY,
        })
    }
}

/// CR 101.2, 611.2a: "you can't lose the game this turn" of an effect names its player alone, with and
/// without a permanent that says the same.
#[test]
fn the_row_an_effect_made_names_its_player() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _guard = FORM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for seat in 0..n4::N as u8 {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut d = Box::new(Dv::ZERO);
        let mut w = Box::new(Sc::ZERO);
        g.shields[0] = gx_state::store::d07_replacement::Shield {
            recipient: u32::from(seat),
            source: 0,
            remaining: u16::MAX,
            source_filter: 0,
            rider: 1,
            bits_controller: 0,
            flags: gx_state::event::emit::shield_flag::BODY,
        };
        g.shields_free[0] &= !1;
        let given = |g: &St, d: &mut Dv, w: &mut Sc| {
            let i = repl_index::pull(g, d, &Given, w).expect("pull");
            i.cant_lose()
        };
        assert_eq!(given(&g, &mut d, &mut w), 1 << seat);
        create(&mut g, &mut d, 1, stub::SELF_CANT_LOSE, 2);
        assert_eq!(given(&g, &mut d, &mut w), 1 << seat | 1 << 2);
    }
}

/// CR 104.3a, 07 "Incremental behaviour": the full, slots and shields forms
/// write the same mask, and the incremental region equals a rebuild.
#[test]
fn the_three_build_forms_write_the_same_mask() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _guard = FORM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(7));
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Sc::ZERO);
    let mut fresh = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, stub::NOBODY_LOSES, 1);
    #[cfg(debug_assertions)]
    repl_index::reset_form_counts();
    assert_eq!(mask(&g, &mut d, &mut w), all_seats(), "the full form");
    #[cfg(debug_assertions)]
    assert_eq!(repl_index::form_counts()[0], 1, "the first build is full");

    // A shields-only change: the kept slot entries keep their mask.
    #[cfg(debug_assertions)]
    let before = repl_index::form_counts();
    EmitDerived::regions(&mut *d).bump(facet::SHIELDS);
    assert_eq!(mask(&g, &mut d, &mut w), all_seats(), "the shields form");
    #[cfg(debug_assertions)]
    assert!(
        repl_index::form_counts()[2] > before[2],
        "the shields form ran"
    );

    // A slot-source change: the slots form adds the new entry's seat.
    #[cfg(debug_assertions)]
    let before = repl_index::form_counts();
    create(&mut g, &mut d, 1, stub::SELF_CANT_LOSE, 2);
    assert_eq!(mask(&g, &mut d, &mut w), all_seats(), "the slots form");
    #[cfg(debug_assertions)]
    assert!(
        repl_index::form_counts()[1] > before[1],
        "the slots form ran"
    );

    // A rebuild from zero writes the same bytes, mask included.
    assert_eq!(
        mask(&g, &mut fresh, &mut w),
        repl_index::read(&*d).unwrap().cant_lose()
    );
    assert_eq!(d.repl_index, fresh.repl_index);
}

/// CR 104.3a: over 50 deterministic stub boards the mask equals the seats
/// the entries would drop a loss for; it is never larger.
#[test]
fn the_mask_equals_the_drop_set_over_fifty_boards() {
    gx_alloc::alone!();
    #[cfg(debug_assertions)]
    let _guard = FORM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut x: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for board in 0..50u32 {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(u64::from(board) + 1));
        let mut d = Box::new(Dv::ZERO);
        let mut w = Box::new(Sc::ZERO);
        let count = 1 + next() % 4;
        for i in 0..count {
            let r = next();
            let card = SLOTS[(r >> 8) as usize % SLOTS.len()];
            let owner = ((r >> 16) as usize % n4::N) as u8;
            create(&mut g, &mut d, i as u16, card, owner);
            if r & (1 << 24) != 0 {
                g.slots[i as usize].status |= status::PHASED_OUT;
            }
            if r & (1 << 25) != 0 {
                g.slots[i as usize].status |= status::FACE_DOWN;
            }
        }
        // A couple of plain cards in other zones are no sources.
        create(&mut g, &mut d, 6, 41, 0);
        let s = ObjRef {
            slot: 6,
            incarnation: g.slots[6].incarnation,
        };
        em(
            &mut g,
            &mut d,
            Event::zone_move(
                0,
                s.to_u32(),
                pack_dest(zone::graveyard(0), Pos::Top),
                Cause::Effect,
            ),
        );
        let want = dropped(&g);
        let got = mask(&g, &mut d, &mut w);
        assert_eq!(
            got, want,
            "board {board}: mask {got:#04x} != drop {want:#04x}"
        );
        assert_eq!(got & !want, 0, "board {board}: the mask is too large");
    }
}
