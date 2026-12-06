//! `ce`'s comparison of the entry list a refresh built with the one `chars`
//! last walked (#536 rows 6 and 7; 06 "Incremental behaviour"): a wipe of
//! filtered statics reaches the battlefield once, layer 2's pairwise test
//! decodes each control entry once, and every case leaves `chars` and
//! `ce_orders` equal to a rebuild from zero, with no walk allocating
//! (CR 611.3a, 613.1b, 613.4c, 613.8a).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` header offsets and `SPECIAL` bits (06 "Incremental behaviour",
/// "Header bits").
const FLAGS_AT: usize = 2;
const FLAG_WIDE: u16 = 2;
const SPECIAL_AT: usize = 8;
const SP_CONTROL_ENTRY: u32 = 8;
const SP_CONTROL_REACHED: u32 = 16;

/// Invented card ids (no card-type word in a name).
const CARD_PLAIN: u16 = 1; // 2/2, no statics
const CARD_ANTHEM: u16 = 2; // 2/2, static: other creatures you control get +1/+1
const CARD_EQUIP: u16 = 3; // Equipment, static: the equipped creature gets +1/+0
const CARD_SELF: u16 = 4; // 2/2, static: this creature gets +0/+1
const CARD_CTL_AURA: u16 = 5; // Aura, static layer 2: you control the enchanted permanent

/// The resolution routine of the third layer-2 control entry: an effect that
/// takes control of the object its scope names (CR 611.2).
const ROUTINE_CTL_REC: u16 = 101;

/// The resolution routine of an "until end of turn" pump: the object its
/// scope names gets +3/+3 (CR 611.2, 613.4c).
const ROUTINE_PUMP_REC: u16 = 102;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const fn part(layer: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

const S_ANTHEM: [Static; 1] = st(2);
const S_EQUIP: [Static; 1] = st(3);
const S_SELF: [Static; 1] = st(4);
const S_CTL_AURA: [Static; 1] = st(5);

/// "Other creatures you control": the filtered scope of a lord (CR 613.4c):
/// not attached, not self-only, not a CDA, so its reach is the battlefield.
const YOU_OTHERS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: true,
    attached: false,
};

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_EQUIP => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            CARD_CTL_AURA => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_ANTHEM => &S_ANTHEM,
            CARD_EQUIP => &S_EQUIP,
            CARD_SELF => &S_SELF,
            CARD_CTL_AURA => &S_CTL_AURA,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            2 => part(layer::L7C, Op::ModPt, 0, 1, 1, YOU_OTHERS),
            3 => part(layer::L7C, Op::ModPt, 0, 1, 0, Filter::ATTACHED),
            4 => part(layer::L7C, Op::ModPt, 0, 0, 1, Filter::SELF),
            // Two statics that read their source's controller: `arg` is the
            // effect's controller (CR 613.1b), as a control Aura's does.
            5 => part(
                layer::L2,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                Filter::ATTACHED,
            ),
            ROUTINE_CTL_REC => part(layer::L2, Op::Control, 0, 0, 0, Filter::SELF),
            ROUTINE_PUMP_REC => part(layer::L7C, Op::ModPt, 0, 3, 3, Filter::SELF),
            _ => return None,
        })
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("emit")
}

fn create_bf(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    let ev = Event::zone_move(0, slot, to, Cause::Create)
        .with_b(u32::from(card) | (u32::from(seat) << 24));
    em(g, d, ev, &[]).to_u32()
}

fn move_to_gy(g: &mut St, d: &mut Dv, obj: u32, owner: u8) {
    let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
    em(g, d, Event::zone_move(0, obj, to, Cause::Destroy), &[]);
}

fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) {
    em(g, d, Event::new(K::Attach, 0).with_a(a).with_b(b), &[]);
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

/// Pulls `ce` alone: the `chars` pull after it walks the delta it left.
fn pull_ce(g: &St, d: &mut Dv, w: &mut Scratch) {
    derive::pull(g, d, &Prog, w, ViewId::Ce).expect("pull ce");
}

/// Whether the last `ce` build was a narrow diff (only static entries added
/// or removed), so `chars` walks the delta set and not every slot.
fn narrow(d: &Dv) -> bool {
    let flags = u16::from_le_bytes([d.ce_orders[FLAGS_AT], d.ce_orders[FLAGS_AT + 1]]);
    flags & FLAG_WIDE == 0
}

fn pull_chars(g: &St, d: &mut Dv, w: &mut Scratch) {
    derive::pull(g, d, &Prog, w, ViewId::Chars).expect("pull chars");
}

fn pull_full(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
        derive::pull(g, d, &Prog, w, v).expect("pull");
    }
}

/// Every `chars` entry, `gen` and `changed` aside (they count this buffer's
/// history, 06 "Data"), plus the `ce_orders` header a full pull leaves.
fn same(a: &Dv, b: &Dv) -> bool {
    let chars = (0..S).all(|s| {
        let mut x = chars::get(&a.view(), s).unwrap_or(ChEntry::ZERO);
        let mut y = chars::get(&b.view(), s).unwrap_or(ChEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    });
    chars && a.ce_orders == b.ce_orders
}

fn special_word(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

fn power(d: &Dv, slot: usize) -> i16 {
    chars::power(&d.view(), slot).unwrap_or(0)
}

fn toughness(d: &Dv, slot: usize) -> i16 {
    chars::toughness(&d.view(), slot).unwrap_or(0)
}

/// A board at rest: every view pulled once from zero.
struct World {
    g: Box<St>,
    d: Box<Dv>,
    full: Box<Dv>,
    w: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = N as u8;
        let mut w = World {
            g,
            d: Box::new(Dv::ZERO),
            full: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
        };
        pull_full(&w.g, &mut w.d, &mut w.w);
        w
    }

    fn create(&mut self, slot: u32, card: u16, seat: u8) -> u32 {
        create_bf(&mut self.g, &mut self.d, slot, card, seat)
    }

    /// The incremental pull after a batch, then the same board from zero.
    fn refresh(&mut self) {
        pull_chars(&self.g, &mut self.d, &mut self.w);
        *self.full = Dv::ZERO;
        pull_full(&self.g, &mut self.full, &mut self.w);
        pull_chars(&self.g, &mut self.full, &mut self.w);
    }
}

/// Row 6: three filtered "other creatures you control get +1/+1" statics
/// (CR 613.4c, 611.3a) leave the battlefield in one wipe. Seat 0 had two of
/// them, seat 1 one: its survivors lose exactly two and one bonuses, and the
/// incremental walk equals a rebuild.
#[test]
fn wipe_of_three_filtered_statics_reaches_every_survivor() {
    let mut w = World::new();
    let a0 = w.create(0, CARD_ANTHEM, 0);
    let a0b = w.create(1, CARD_ANTHEM, 0);
    w.create(2, CARD_PLAIN, 0);
    let a1 = w.create(3, CARD_ANTHEM, 1);
    w.create(4, CARD_PLAIN, 1);
    w.create(5, CARD_PLAIN, 2);
    w.create(6, CARD_PLAIN, 3);
    w.refresh();
    assert_eq!((power(&w.d, 2), toughness(&w.d, 2)), (4, 4), "two lords");
    assert_eq!((power(&w.d, 4), toughness(&w.d, 4)), (3, 3), "one lord");
    assert_eq!((power(&w.d, 5), toughness(&w.d, 5)), (2, 2), "no lord");
    assert_eq!((power(&w.d, 6), toughness(&w.d, 6)), (2, 2), "no lord");

    let armed = gx_alloc::check::arm();
    // One batch: the three sources leave, nothing the survivors did moved.
    move_to_gy(&mut w.g, &mut w.d, a0, 0);
    move_to_gy(&mut w.g, &mut w.d, a0b, 0);
    move_to_gy(&mut w.g, &mut w.d, a1, 1);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "a wipe of three statics is a narrow diff");
    w.refresh();
    assert_eq!(
        (power(&w.d, 2), toughness(&w.d, 2)),
        (2, 2),
        "seat 0 loses both bonuses whose sources left"
    );
    assert_eq!(
        (power(&w.d, 4), toughness(&w.d, 4)),
        (2, 2),
        "seat 1 loses the one bonus whose source left"
    );
    assert_eq!((power(&w.d, 5), toughness(&w.d, 5)), (2, 2));
    assert_eq!((power(&w.d, 6), toughness(&w.d, 6)), (2, 2));
    assert!(
        same(&w.d, &w.full),
        "wipe: incremental chars equals rebuild"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Row 6, both directions: one filtered source enters while another leaves in
/// the same batch, so the one battlefield reach covers both.
#[test]
fn source_enters_while_another_leaves_in_one_batch() {
    let mut w = World::new();
    let a0 = w.create(0, CARD_ANTHEM, 0);
    w.create(1, CARD_PLAIN, 0);
    w.create(2, CARD_PLAIN, 1);
    w.refresh();
    assert_eq!((power(&w.d, 1), toughness(&w.d, 1)), (3, 3));
    assert_eq!((power(&w.d, 2), toughness(&w.d, 2)), (2, 2));

    let armed = gx_alloc::check::arm();
    move_to_gy(&mut w.g, &mut w.d, a0, 0);
    w.create(4, CARD_ANTHEM, 1);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(
        narrow(&w.d),
        "a static in and a static out is a narrow diff"
    );
    w.refresh();
    assert_eq!(
        (power(&w.d, 1), toughness(&w.d, 1)),
        (2, 2),
        "seat 0 lost the lord that left"
    );
    assert_eq!(
        (power(&w.d, 2), toughness(&w.d, 2)),
        (3, 3),
        "seat 1 gained the lord that entered"
    );
    assert_eq!(power(&w.d, 4), 2, "a lord does not pump itself");
    assert!(
        same(&w.d, &w.full),
        "swap: incremental chars equals rebuild"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Row 6, the one-slot branches: an attached part's host keeps its one-slot
/// reach when the attached source leaves, and a self-only part's source keeps
/// its own slot. The host did nothing, so only the entry's reach walks it.
#[test]
fn attached_host_and_self_source_keep_their_one_slot_reach() {
    let mut w = World::new();
    let host = w.create(0, CARD_PLAIN, 0);
    let eq = w.create(1, CARD_EQUIP, 0);
    let own = w.create(2, CARD_SELF, 0);
    w.create(3, CARD_PLAIN, 0);
    attach_to(&mut w.g, &mut w.d, eq, host);
    w.refresh();
    assert_eq!(
        (power(&w.d, 0), toughness(&w.d, 0)),
        (3, 2),
        "equipped host"
    );
    assert_eq!((power(&w.d, 2), toughness(&w.d, 2)), (2, 3), "self pump");

    let armed = gx_alloc::check::arm();
    move_to_gy(&mut w.g, &mut w.d, eq, 0);
    move_to_gy(&mut w.g, &mut w.d, own, 0);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "one-slot reaches stay narrow");
    w.refresh();
    assert_eq!(
        (power(&w.d, 0), toughness(&w.d, 0)),
        (2, 2),
        "the host loses the departed Equipment's bonus"
    );
    assert!(same(&w.d, &w.full), "one-slot: incremental equals rebuild");
    assert_eq!(armed.disarm(), 0);
}

/// Row 7: three layer-2 control entries, two of them statics that read their
/// source's controller (CR 613.1b, 613.8a). `CONTROL_REACHED` is what the
/// pairwise test answers, and the incremental `chars` equals a rebuild once
/// the attachment that made one source reachable is gone.
#[test]
fn layer2_pairwise_control_reach_matches_a_rebuild() {
    let mut w = World::new();
    let c0 = w.create(0, CARD_PLAIN, 0);
    let a1 = w.create(1, CARD_CTL_AURA, 1);
    let a2 = w.create(2, CARD_CTL_AURA, 2);
    let c1 = w.create(3, CARD_PLAIN, 0);
    attach_to(&mut w.g, &mut w.d, a1, c0);
    attach_to(&mut w.g, &mut w.d, a2, a1);
    // The third layer-2 entry is a resolved effect, so it reads no source's
    // controller; it is a candidate for another entry's reach, not a reader.
    add_record(&mut w.g, &mut w.d, c1, c1, ROUTINE_CTL_REC, 2);
    w.refresh();
    assert_ne!(
        special_word(&w.d) & SP_CONTROL_ENTRY,
        0,
        "three layer-2 control entries"
    );
    assert_ne!(
        special_word(&w.d) & SP_CONTROL_REACHED,
        0,
        "the second Aura reaches the first one's source"
    );
    assert_eq!(
        special_word(&w.d),
        special_word(&w.full),
        "incremental SPECIAL equals rebuild"
    );

    let armed = gx_alloc::check::arm();
    // a2 leaves a1: no other control entry reaches a source now.
    em(
        &mut w.g,
        &mut w.d,
        Event::new(K::Unattach, 0).with_a(a2),
        &[],
    );
    w.refresh();
    assert_eq!(
        special_word(&w.d) & SP_CONTROL_REACHED,
        0,
        "no pair reaches a source, as a rebuild answers"
    );
    assert_eq!(special_word(&w.d), special_word(&w.full));
    assert!(same(&w.d, &w.full), "layer 2: incremental equals rebuild");

    // And the pair comes back when the Aura re-attaches to the other one.
    attach_to(&mut w.g, &mut w.d, a2, a1);
    w.refresh();
    assert_ne!(
        special_word(&w.full) & SP_CONTROL_REACHED,
        0,
        "rebuild sees the pair again"
    );
    assert_eq!(special_word(&w.d), special_word(&w.full));
    assert!(same(&w.d, &w.full));
    assert_eq!(armed.disarm(), 0);
}

/// Row 7's fallback: a layer-2 range with more than the fixed array holds
/// (32) keeps the pairwise decode, and answers the same way. Only `ce` is
/// pulled: `chars` stalls on such a board (its own layer-2 group holds 32).
#[test]
fn more_than_max_control_entries_use_the_pairwise_decode() {
    let mut w = World::new();
    let mut full = Box::new(Dv::ZERO);
    // 33 control Auras, so the 33rd finds the fixed array full.
    let host = w.create(0, CARD_PLAIN, 0);
    let mut a = [0u32; 33];
    for (k, obj) in a.iter_mut().enumerate() {
        *obj = w.create(1 + k as u32, CARD_CTL_AURA, (k % N) as u8);
    }
    attach_to(&mut w.g, &mut w.d, a[0], host);
    attach_to(&mut w.g, &mut w.d, a[1], a[0]); // the pair: the second one's host

    pull_ce(&w.g, &mut w.d, &mut w.w);
    pull_ce(&w.g, &mut full, &mut w.w);
    assert_eq!(
        special_word(&w.d) & SP_CONTROL_ENTRY,
        SP_CONTROL_ENTRY,
        "33 layer-2 control entries"
    );
    assert_ne!(
        special_word(&w.d) & SP_CONTROL_REACHED,
        0,
        "the pairwise decode still sees the pair"
    );
    assert_eq!(special_word(&w.d), special_word(&full));

    let armed = gx_alloc::check::arm();
    em(
        &mut w.g,
        &mut w.d,
        Event::new(K::Unattach, 0).with_a(a[1]),
        &[],
    );
    *full = Dv::ZERO;
    pull_ce(&w.g, &mut w.d, &mut w.w);
    pull_ce(&w.g, &mut full, &mut w.w);
    assert_eq!(
        special_word(&w.d) & SP_CONTROL_REACHED,
        0,
        "unattached: the pairwise decode names no pair"
    );
    assert_eq!(special_word(&w.d), special_word(&full));
    assert_eq!(armed.disarm(), 0);
}

/// The narrow record path: a pump record scoped to one object comes and goes
/// (a resolved "target creature gets +3/+3 until end of turn" and its end at
/// cleanup, CR 611.2, 514.2) as a narrow diff that walks only that object, and
/// the incremental walk equals a rebuild each time. A second record of the
/// same routine on another object keeps its own reach.
#[test]
fn a_pump_record_comes_and_goes_narrowly() {
    let mut w = World::new();
    let x = w.create(0, CARD_PLAIN, 0);
    let y = w.create(1, CARD_PLAIN, 1);
    w.create(2, CARD_ANTHEM, 0);
    w.create(3, CARD_PLAIN, 0);
    w.refresh();
    assert_eq!(power(&w.d, 0), 3, "the lord's bonus");

    let armed = gx_alloc::check::arm();
    add_record(&mut w.g, &mut w.d, x, x, ROUTINE_PUMP_REC, 0);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "a record scoped to one object comes narrowly");
    w.refresh();
    assert_eq!((power(&w.d, 0), toughness(&w.d, 0)), (6, 6));
    assert_eq!((power(&w.d, 1), toughness(&w.d, 1)), (2, 2));
    assert!(same(&w.d, &w.full), "add: incremental chars equals rebuild");

    let mut rec = CeRecord::ZERO;
    (rec.src, rec.scope, rec.routine) = (y, y, ROUTINE_PUMP_REC);
    rec.set_controller(1);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    em(
        &mut w.g,
        &mut w.d,
        Event::new(K::CeAdd, 0).with_c(1),
        &words,
    );
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "a second record on another object");
    w.refresh();
    assert_eq!((power(&w.d, 1), toughness(&w.d, 1)), (5, 5));
    assert!(
        same(&w.d, &w.full),
        "second add: incremental chars equals rebuild"
    );

    em(&mut w.g, &mut w.d, Event::new(K::CeEnd, 0).with_c(0), &[]);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "its end at cleanup goes narrowly");
    w.refresh();
    assert_eq!((power(&w.d, 0), toughness(&w.d, 0)), (3, 3));
    assert_eq!((power(&w.d, 1), toughness(&w.d, 1)), (5, 5));
    assert!(same(&w.d, &w.full), "end: incremental chars equals rebuild");

    // The pumped object leaves: its record stays, scoped to an object gone.
    move_to_gy(&mut w.g, &mut w.d, y, 1);
    w.refresh();
    em(&mut w.g, &mut w.d, Event::new(K::CeEnd, 0).with_c(1), &[]);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "a record whose object left goes narrowly");
    w.refresh();
    assert!(
        same(&w.d, &w.full),
        "gone: incremental chars equals rebuild"
    );
    assert_eq!(armed.disarm(), 0);
}

/// #362 item 2: a plain re-attach restamps the Equipment's entry (CR 613.7e),
/// and the refresh stays narrow whether or not statics entered after it, so
/// `chars` walks the two hosts and not every slot.
fn reattach_restamp(later_statics: bool) {
    let mut w = World::new();
    let host_a = w.create(0, CARD_PLAIN, 0);
    let host_b = w.create(1, CARD_PLAIN, 0);
    let eq = w.create(2, CARD_EQUIP, 0);
    if later_statics {
        w.create(3, CARD_ANTHEM, 1);
        w.create(4, CARD_SELF, 1);
    }
    w.create(5, CARD_PLAIN, 1);
    attach_to(&mut w.g, &mut w.d, eq, host_a);
    w.refresh();
    assert_eq!(power(&w.d, 0), 3, "equipped host A");

    let armed = gx_alloc::check::arm();
    attach_to(&mut w.g, &mut w.d, eq, host_b);
    pull_ce(&w.g, &mut w.d, &mut w.w);
    assert!(narrow(&w.d), "a re-attach restamp stays narrow");
    w.refresh();
    assert_eq!(power(&w.d, 0), 2, "host A lost the bonus");
    assert_eq!(power(&w.d, 1), 3, "host B gained the bonus");
    assert!(same(&w.d, &w.full), "re-attach: incremental equals rebuild");
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn reattach_restamp_stays_narrow() {
    reattach_restamp(true);
}

#[test]
fn reattach_restamp_alone_stays_narrow() {
    reattach_restamp(false);
}
