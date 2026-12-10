//! Layer 5 (colours) in dependency order (CR 613.8, 613.8a, 613.8b, 613.8c,
//! 613.1e): a layer-5 effect whose scope filter reads colours waits for every
//! layer-5 effect that would change the colours that filter tests, whatever
//! the timestamps (613.8a). A loop of waits falls back to timestamp order
//! (613.8b); a game with no such pair keeps the plain loop, runs no trial, and
//! the header bit is clear. After each test the walk over R equals a rebuild,
//! and nothing allocates.

gx_alloc::install!();

use std::sync::RwLock;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Clause, sig};
use gx_state::event::{Event, EventKind, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::Buffer;

/// WUBRG colour bits (CR 105.2) and the colour byte's multicoloured bit.
const WHITE: u8 = 1;
const BLUE: u8 = 1 << 1;
const RED: u8 = 1 << 2;
const GREEN: u8 = 1 << 4;
const MULTI: u8 = 1 << 6;

/// `ce_orders` header `SPECIAL` offset and the `COLOUR_REACHED` bit.
const SPECIAL_AT: usize = 8;
const SP_COLOUR_REACHED: u32 = 1 << 19;

/// Cards (named without card-type words):
/// - 1: a red 1/1 creature (CR 105.2);
/// - 2: a white 1/1 creature.
///
/// Statics, each an enchantment:
/// - 6: each white creature is also blue (layer 5, program filter white);
/// - 7: each creature is white (layer 5, no program filter);
/// - 8: each creature is also green (layer 5, no program filter);
/// - 20: each white creature becomes blue (layer 5, program filter white);
/// - 21: each white creature becomes green (layer 5, program filter white).
struct Prog {
    white: pf::Filter,
}

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const S6: [Static; 1] = st(6);
const S7: [Static; 1] = st(7);
const S8: [Static; 1] = st(8);
const S20: [Static; 1] = st(20);
const S21: [Static; 1] = st(21);

const fn part(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L5,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

const fn creatures() -> Filter {
    Filter {
        self_only: false,
        types_any: CREATURE,
        ctl: Rel::Any,
        other: false,
        attached: false,
    }
}

/// The filter "the signature has colour bit `bits`".
fn sig_has(at: u32, bits: u128) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.clauses[0] = Clause {
        mask: bits << at,
        want: bits << at,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

impl Prog {
    fn new() -> Self {
        Self {
            white: sig_has(sig::COLOURS, u128::from(WHITE)),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, colours) = match card {
            1 => (CREATURE, RED),
            2 => (CREATURE, WHITE),
            _ => (ENCHANTMENT, 0),
        };
        Face {
            types,
            colours,
            power: if types == CREATURE { 1 } else { 0 },
            toughness: if types == CREATURE { 1 } else { 0 },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            6 => &S6,
            7 => &S7,
            8 => &S8,
            20 => &S20,
            21 => &S21,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            6 => part(Op::AddColors, u64::from(BLUE), creatures()),
            7 => part(Op::SetColors, u64::from(WHITE), creatures()),
            8 => part(Op::AddColors, u64::from(GREEN), creatures()),
            20 => part(Op::SetColors, u64::from(BLUE), creatures()),
            21 => part(Op::SetColors, u64::from(GREEN), creatures()),
            _ => return None,
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        (part == 0 && matches!(routine, 6 | 20 | 21)).then_some(&self.white)
    }
}

/// Serialises the trial-count test against the others in this binary.
static TRIAL_LOCK: RwLock<()> = RwLock::new(());

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    full: Box<Dv>,
    w: Box<Scratch>,
    p: Prog,
}

impl Game {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            full: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p: Prog::new(),
        }
    }
    fn em(&mut self, ev: Event, payload: &[u16]) -> u32 {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, payload)
            .expect("emit")
            .to_u32()
    }
    fn create(&mut self, slot: u32, card: u32, owner: u32) -> u32 {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(
            Event::zone_move(0, slot, to, Cause::Create).with_b(card | owner << 24),
            &[],
        )
    }
    /// Dirties only `obj` with a +1/+1 counter (CR 122.1).
    fn counter(&mut self, obj: u32) {
        let ev = Event::new(EventKind::AddCounters, 0)
            .with_seat(SEAT_NONE)
            .with_a(obj)
            .with_c(1 | 1 << 8);
        self.em(ev, &[]);
    }
    /// Pulls `chars` incrementally, armed.
    fn pull(&mut self) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
    }
    /// Whether the walk over R gives what a rebuild from zero gives, on the
    /// chars entries and on the header.
    fn rebuilt_same(&mut self) -> bool {
        *self.full = Dv::ZERO;
        chars::pull(&*self.g, &mut *self.full, &self.p, &mut *self.w).expect("full");
        (0..S).all(|s| self.entry(&self.d, s) == self.entry(&self.full, s))
            && self.d.ce_entries == self.full.ce_entries
            && self.d.ce_orders == self.full.ce_orders
            && self.d.sba_cand == self.full.sba_cand
    }
    fn entry(&self, d: &Dv, s: usize) -> ChEntry {
        let mut e = chars::get(&d.view(), s).unwrap_or(ChEntry::ZERO);
        (e.r#gen, e.changed) = (0, 0);
        e
    }
    /// The colour byte of slot `s` after layer 5.
    fn colours(&self, s: usize) -> u8 {
        chars::colours(&self.entry(&self.d, s))
    }
    fn special(&self) -> u32 {
        let b = &self.d.ce_orders[SPECIAL_AT..SPECIAL_AT + 4];
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }
}

/// CR 613.8a, 613.1e: an older "each white creature is also blue" waits for a
/// newer "each creature is white", so the creature ends white and blue.
#[test]
fn an_older_colour_filtered_effect_waits_for_the_newer_colour_setter() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut x = Game::new();
    x.create(0, 1, 0);
    x.create(1, 6, 0); // older: white creatures are also blue
    x.create(2, 7, 0); // newer: creatures are white
    x.pull();
    assert_eq!(
        x.colours(0),
        WHITE | BLUE | MULTI,
        "613.8a: the older colour filter waits for the newer colour setter"
    );
    assert_eq!(x.special() & SP_COLOUR_REACHED, SP_COLOUR_REACHED);
}

/// CR 613.8a, 613.7: the same pair with the setter older gives the same
/// colours (timestamp order and dependency order agree).
#[test]
fn the_same_pair_in_the_other_timestamp_order_gives_the_same_colours() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut x = Game::new();
    x.create(0, 1, 0);
    x.create(1, 7, 0); // older: creatures are white
    x.create(2, 6, 0); // newer: white creatures are also blue
    x.pull();
    assert_eq!(
        x.colours(0),
        WHITE | BLUE | MULTI,
        "both orders end white and blue"
    );
    assert!(x.rebuilt_same());
}

/// CR 613.8b: two layer-5 effects each filtered on white, each removing white,
/// form a loop; the earliest entry on the cycle goes first and the other then
/// finds no member, so the colours follow the timestamps in both orders.
#[test]
fn a_colour_loop_falls_back_to_timestamp_order() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());

    // Each white creature becomes blue (older) then green (newer): blue holds.
    let mut x = Game::new();
    x.create(0, 2, 0); // a white creature
    x.create(1, 20, 0);
    x.create(2, 21, 0);
    x.pull();
    assert_eq!(x.colours(0), BLUE, "the older loop entry goes first");
    assert!(x.rebuilt_same());

    // The other timestamp order: green holds.
    let mut y = Game::new();
    y.create(0, 2, 0);
    y.create(1, 21, 0);
    y.create(2, 20, 0);
    y.pull();
    assert_eq!(y.colours(0), GREEN, "the older loop entry goes first");
    assert!(y.rebuilt_same());
}

/// With no dependent colour pair (`COLOUR_REACHED` clear), the layer-5 run
/// takes the plain loop and runs zero trials.
#[test]
fn a_game_without_a_dependent_colour_pair_takes_the_plain_loop() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let mut x = Game::new();
    x.create(0, 1, 0);
    x.create(1, 7, 0); // creatures are white
    x.create(2, 8, 0); // creatures are also green, unfiltered: no pair
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    x.pull();
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "the plain loop must run no trial when COLOUR_REACHED is clear"
    );
    assert_eq!(x.special() & SP_COLOUR_REACHED, 0);
    assert_eq!(
        x.colours(0),
        WHITE | GREEN | MULTI,
        "both unfiltered effects still apply, in timestamp order"
    );
    assert!(x.rebuilt_same());

    // Contrast: a colour-filtered effect beside a colour setter sets the bit,
    // and this second pull walks over a widened R: it still matches a rebuild.
    x.create(3, 6, 0);
    x.pull();
    assert_eq!(x.special() & SP_COLOUR_REACHED, SP_COLOUR_REACHED);
    assert_eq!(
        x.colours(0),
        WHITE | GREEN | BLUE | MULTI,
        "the white creature is also blue"
    );
    assert!(x.rebuilt_same());
}

/// 06 "Incremental behaviour": the walk over R equals a rebuild for the
/// dependent pair, on the first refresh and on a second one that changes
/// nothing.
#[test]
fn the_incremental_walk_equals_a_rebuild_for_the_dependent_pair() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut x = Game::new();
    x.create(0, 1, 0);
    x.create(1, 6, 0);
    x.create(2, 7, 0);
    x.pull();
    assert!(x.rebuilt_same(), "the first refresh differs from a rebuild");
    x.pull();
    assert!(
        x.rebuilt_same(),
        "a refresh that changes nothing differs from a rebuild"
    );
}

/// CR 613.8a: the pair's dependency is decided by a creature that the refresh
/// does not touch (a red one the newer setter makes white), so a walk over R
/// alone would order the two effects by timestamp and the dirtied creature
/// would keep only the newer one's colours: with `COLOUR_REACHED` set, R is
/// every slot and the pair is ordered the same way as a rebuild orders it.
#[test]
fn a_dependency_decided_outside_the_dirty_slot_still_orders_the_pair() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut x = Game::new();
    x.create(0, 2, 0); // a white creature, never dirtied
    x.create(1, 1, 0); // a red creature, never dirtied
    let dirty = x.create(2, 2, 0); // a white creature, dirtied below
    x.create(3, 6, 0); // older: white creatures are also blue
    x.create(4, 7, 0); // newer: creatures are white
    x.pull();
    assert_eq!(x.colours(2), WHITE | BLUE | MULTI);
    x.counter(dirty);
    x.pull();
    assert_eq!(
        x.colours(2),
        WHITE | BLUE | MULTI,
        "the blue from the older effect survives the newer setter"
    );
    assert!(x.rebuilt_same());
}

/// CR 105.3, 613.1e, 400.7a, 400.7: a layer-5 `CeRecord` scoped to a spell on
/// the stack sets its colours, carries to the permanent when it resolves onto
/// the battlefield (400.7a), and ends when that permanent moves to a graveyard
/// (400.7); each incremental pull matches a rebuild with zero allocations.
#[test]
fn layer_five_record_applies_on_stack_carries_to_battlefield_and_ends_in_graveyard() {
    gx_alloc::alone!();
    use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
    use gx_state::store::d06_layers::CeRecord;
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut x = Game::new();
    x.g.header.seat_fields[0] = N as u8;
    let spell = x.em(
        Event::zone_move(0, 0, pack_dest(zone::stack(N), Pos::Top), Cause::Create).with_b(1),
        &[],
    );
    x.pull();
    assert_eq!(x.colours(0) & 0x1f, RED);
    let mut rec = CeRecord {
        src: spell,
        scope: spell,
        routine: 7,
        layer: layer::L5,
        dur_kind: dur::INDEFINITE,
        ..CeRecord::ZERO
    };
    rec.set_controller(0);
    rec.set_flags(ce_flag::LOCKED);
    let mut payload = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut payload));
    x.em(Event::new(EventKind::CeAdd, 0).with_c(0), &payload);
    x.pull();
    assert_eq!(x.colours(0) & 0x1f, WHITE);
    assert!(x.rebuilt_same());
    let perm = x.em(
        Event::zone_move(
            0,
            spell,
            pack_dest(zone::battlefield(N), Pos::Bottom),
            Cause::Resolve,
        ),
        &[],
    );
    x.pull();
    assert_eq!(x.colours(0) & 0x1f, WHITE);
    assert!(x.rebuilt_same());
    x.em(
        Event::zone_move(
            0,
            perm,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        ),
        &[],
    );
    x.pull();
    assert_eq!(x.colours(0) & 0x1f, RED);
    assert!(x.rebuilt_same());
}
