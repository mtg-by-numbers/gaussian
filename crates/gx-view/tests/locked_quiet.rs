//! CR 611.2c, 400.7: a resolved effect that locks in its set of objects leaves
//! `ce` quiet when a member moves, as long as a rebuild would write the bytes
//! `ce` holds: the header's checksum reads the sets only of records whose
//! entries cannot change narrowly (and every set under a risky header bit),
//! and each record entry holds whether its set has a member off the
//! battlefield. Each test ends with a comparison against a refresh from zero.
//!
//! A rebuild is seen through the program: it asks every used slot for its
//! statics, the quiet test only a dirty one.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::CREATURE;
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{ChEntry, CeRecord};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_prog::filter::{Atom, Clause, Filter as ProgFilter, atom, cmp, patch, sig};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::derive::{self, Buffer as _, Pull, ViewId};
use gx_view::chars::{self, kw};

/// A 2/2 creature; the same with an anthem (the other creatures you control
/// get +1/+1), so the board has a static source.
const PLAIN: u16 = 1;
const LORD: u16 = 2;
/// Resolved effects: +3/+3, the objects lose all abilities, take another
/// controller, get +1/+1 for each creature their controller controls.
const PUMP: u16 = 100;
const HUSH: u16 = 101;
const CONTROL: u16 = 102;
const COUNTED: u16 = 103;
/// A narrow effect (a colour added, nothing reads it), a layer-4 type added,
/// and the built-in routine of a permanent that entered as a copy.
const NARROW: u16 = 106;
const TYPER: u16 = 105;
const COPYING: u16 = 0xFFFA;
/// Creatures with a static whose scope filter reads power (+1/+1 at layer 7c)
/// or card types (a type added at layer 4): each depends on the effect that
/// writes what it reads (CR 613.8a).
const READS_POWER: u16 = 3;
const READS_TYPES: u16 = 4;
/// Creatures whose scope filter reads colours (layer 5) or a keyword (layer 6),
/// and the effects that write them: a colour added, flying given.
const READS_COLOURS: u16 = 5;
const READS_KEYWORD: u16 = 6;
const GIVES_FLYING: u16 = 107;

const S_LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

const S_READS_POWER: [Static; 1] = [Static {
    routine: READS_POWER,
    parts: 1,
    zones: 0,
}];
const S_READS_TYPES: [Static; 1] = [Static {
    routine: READS_TYPES,
    parts: 1,
    zones: 0,
}];
const S_READS_COLOURS: [Static; 1] = [Static {
    routine: READS_COLOURS,
    parts: 1,
    zones: 0,
}];
const S_READS_KEYWORD: [Static; 1] = [Static {
    routine: READS_KEYWORD,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, arg: u64, pt: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: pt,
        t: pt,
        from_regs: false,
        cda: false,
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

struct Prog {
    /// Slots asked for statics: a rebuild asks every used one.
    asked: Cell<u64>,
    power: ProgFilter,
    typed: ProgFilter,
    coloured: ProgFilter,
    flying: ProgFilter,
}

/// A filter whose one clause tests the signature bit `bit`.
fn clause(bit: u32) -> ProgFilter {
    let mut f = ProgFilter::ANY;
    let m = 1u128 << bit;
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

/// A filter of one atom of `kind`, with the reads it implies.
fn reading(kind: u8, value: i16) -> ProgFilter {
    let mut f = ProgFilter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: cmp::GE,
        value,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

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
        self.asked.set(self.asked.get() + 1);
        match card {
            LORD => &S_LORD,
            READS_POWER => &S_READS_POWER,
            READS_TYPES => &S_READS_TYPES,
            READS_COLOURS => &S_READS_COLOURS,
            READS_KEYWORD => &S_READS_KEYWORD,
            _ => &[],
        }
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, _part: u8) -> Option<&ProgFilter> {
        match routine {
            READS_POWER => Some(&self.power),
            READS_TYPES => Some(&self.typed),
            READS_COLOURS => Some(&self.coloured),
            READS_KEYWORD => Some(&self.flying),
            _ => None,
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
                1,
                Filter {
                    ctl: Rel::You,
                    other: true,
                    ..CREATURES
                },
            ),
            PUMP | READS_POWER => part(layer::L7C, Op::ModPt, 0, 3, CREATURES),
            NARROW | READS_COLOURS => part(layer::L5, Op::AddColors, 1, 0, CREATURES),
            READS_KEYWORD => part(layer::L6, Op::AddKeywords, kw::TRAMPLE, 0, CREATURES),
            GIVES_FLYING => part(layer::L6, Op::AddKeywords, kw::FLYING, 0, CREATURES),
            TYPER | READS_TYPES => part(layer::L4, Op::AddTypes, 1, 0, CREATURES),
            HUSH => part(layer::L6, Op::RemoveAll, 0, 0, CREATURES),
            CONTROL => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, CREATURES)
            },
            COUNTED => part(
                layer::L7C,
                Op::ModPtCount,
                u64::from(CREATURE) | 1 << 16,
                1,
                CREATURES,
            ),
            _ => return None,
        })
    }
}

/// Slots 0..9 creatures (the lord is slot 9) and the pulled views.
struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    p: Prog,
    marked: bool,
}

impl World {
    fn new() -> Self {
        Self::with(PLAIN)
    }

    /// The board with `card` in slot 8, where the others are plain.
    fn with(card8: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p: Prog {
                asked: Cell::new(0),
                power: reading(atom::POWER, 0),
                typed: reading(atom::TYPE_ANY, CREATURE as i16),
                coloured: clause(sig::COLOURS),
                flying: clause(sig::KEYWORDS + kw::FLYING.trailing_zeros()),
            },
            marked: false,
        };
        for s in 0..10u32 {
            let card = match s {
                // The lord's +1/+1 is a power writer in the reader's layer: it
                // would keep the dependency bit set for good.
                9 if card8 != READS_POWER => LORD,
                8 => card8,
                _ => PLAIN,
            };
            let seat = s % N as u32;
            let to = pack_dest(zone::battlefield(N), Pos::Bottom);
            let ev = Event::zone_move(0, s, to, Cause::Create).with_b(u32::from(card) | seat << 24);
            w.em(ev, &[]);
        }
        w
    }

    fn em(&mut self, ev: Event, p: &[u16]) {
        let (g, d) = (&mut *self.g, &mut *self.d);
        if self.marked {
            emit::<Undo, (), St>(g, d, &mut (), &ev, p).expect("emit");
        } else {
            emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("emit");
        }
    }

    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }

    /// Writes record row `k`: `routine` locked on the slots of the bits `set`.
    fn record(&mut self, k: u32, routine: u16, set: u16) {
        let mut rec = CeRecord::ZERO;
        rec.src = self.obj(0);
        rec.scope = ce_scope::SET + k;
        rec.routine = routine;
        rec.set_controller(1);
        let mut words = [0u16; RECORD_WORDS + S / 16];
        assert!(record_to_words(&rec, &mut words));
        words[RECORD_WORDS] = set;
        self.em(Event::new(K::CeAdd, 0).with_c(k), &words);
    }

    fn end(&mut self, k: u32) {
        self.em(Event::new(K::CeEnd, 0).with_c(k), &[]);
    }

    fn move_to(&mut self, slot: u16, to: u8) {
        let ev = Event::zone_move(0, self.obj(slot), pack_dest(to, Pos::Top), Cause::Effect);
        self.em(ev, &[]);
    }

    fn leave(&mut self, slot: u16) {
        self.move_to(slot, zone::graveyard(0));
    }

    fn enter(&mut self, slot: u16) {
        self.move_to(slot, zone::battlefield(N));
    }

    /// Pulls `ce` and `chars`: whether `ce` rebuilt (a quiet refresh tests no
    /// entry; a build reports its count).
    fn pull(&mut self) -> bool {
        let armed = gx_alloc::check::arm();
        let mut rebuilt = false;
        for v in [ViewId::Ce, ViewId::Chars] {
            let got = derive::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w, v).expect("pull");
            if v == ViewId::Ce {
                rebuilt = matches!(got, Pull::Refreshed { entries, .. } if entries > 0);
            }
        }
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        rebuilt
    }

    /// The pulled `ce` and `chars` equal a refresh from zero.
    fn matches_zero(&mut self, what: &str) {
        let mut full = Box::new(Dv::ZERO);
        derive::pull(&*self.g, &mut *full, &self.p, &mut *self.w, ViewId::Chars).expect("full");
        let (a, b) = (self.d.view(), full.view());
        for s in 0..S {
            let z = ChEntry::ZERO;
            let mut x = chars::get(&a, s).unwrap_or(z);
            let mut y = chars::get(&b, s).unwrap_or(z);
            (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
            assert_eq!(x, y, "{what}: chars of slot {s}");
        }
        assert_eq!(self.d.ce_entries, full.ce_entries, "{what}: ce entries");
        assert_eq!(self.d.ce_orders, full.ce_orders, "{what}: ce header");
    }

    fn power(&self, slot: usize) -> i16 {
        chars::power(&self.d.view(), slot).expect("slot")
    }
}

/// A board with record 0 (`routine` on slots 2, 3 and 4), pulled once.
fn locked(routine: u16) -> World {
    let mut w = World::new();
    w.record(0, routine, 0b1_1100);
    assert!(w.pull(), "the first pull builds");
    w.matches_zero("open");
    w
}

/// CR 400.7, 611.2c: a member of a narrow effect's set leaves the battlefield:
/// the set shrinks, no entry changes, and `chars` still takes its size back.
#[test]
fn one_member_leaves_a_narrow_set() {
    let mut w = locked(PUMP);
    assert_eq!(w.power(3), 5);
    w.leave(3);
    assert!(!w.pull(), "a member of a narrow set rebuilt ce");
    w.matches_zero("one member leaves");
    assert_eq!((w.power(2), w.power(4)), (5, 5));
    w.leave(2);
    assert!(!w.pull(), "a second member rebuilt ce");
    w.matches_zero("two members leave");
}

/// The last member leaves: the record stays with an empty set.
#[test]
fn the_last_member_of_a_locked_set_leaves() {
    let mut w = World::new();
    w.record(0, PUMP, 1 << 5);
    assert!(w.pull());
    assert_eq!(w.power(5), 6, "2, the lord's 1 and the effect's 3");
    w.leave(5);
    assert!(!w.pull(), "the last member rebuilt ce");
    w.matches_zero("last member");
    w.enter(5);
    assert!(!w.pull(), "a back-again object rebuilt ce");
    assert_eq!(w.power(5), 3, "a new object is in no set (400.7)");
    w.matches_zero("back again");
}

/// An effect whose size is counted is in the checksum with its set: a member
/// leaving moves the sum, so `ce` rebuilds.
#[test]
fn one_member_leaves_a_counted_set() {
    let mut w = locked(COUNTED);
    w.leave(3);
    assert!(w.pull(), "a counted effect's member left quietly");
    w.matches_zero("counted");
}

/// Under each risky header bit, any set is in the checksum.
#[test]
fn a_locked_set_under_each_risky_bit_still_rebuilds() {
    for risky in [HUSH, CONTROL] {
        let mut w = World::new();
        w.record(1, risky, 1 << 6);
        w.record(0, PUMP, 0b1_1100);
        assert!(w.pull());
        w.matches_zero("open");
        w.leave(3);
        assert!(w.pull(), "routine {risky}: a member left quietly");
        w.matches_zero("risky");
        // Once the risky record ends the bit goes, and the narrow set is quiet.
        w.end(1);
        assert!(w.pull(), "the record's end rebuilds");
        w.leave(2);
        assert!(!w.pull(), "routine {risky}: quiet again without the bit");
        w.matches_zero("after the risky record");
    }
}

/// A member off the battlefield (a set can hold one, CR 611.2c) sets the
/// entry's flag; it leaves the set by entering, and the flag follows.
#[test]
fn a_locked_member_off_the_battlefield() {
    let mut w = World::new();
    w.leave(4);
    assert!(w.pull());
    w.record(0, PUMP, 0b1_1100);
    assert!(w.pull());
    w.matches_zero("opened with a member in the graveyard");
    // The object in the graveyard goes to the battlefield: it leaves the set
    // and the flag falls, which a rebuild writes.
    w.enter(4);
    assert!(w.pull(), "the flag did not follow");
    w.matches_zero("the member entered");
    // An on-battlefield member leaving puts one off the field: no set grows.
    w.leave(3);
    assert!(!w.pull(), "a member leaving rebuilt ce");
    w.matches_zero("the member left");
}

/// A rollback over a member's leaving, a record's end and a record's add.
#[test]
fn a_rollback_over_a_locked_set() {
    let mut w = locked(PUMP);
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
    w.marked = true;
    w.leave(3);
    w.leave(2);
    assert!(!w.pull());
    w.matches_zero("under the mark");
    w.record(1, COUNTED, 1 << 7);
    w.pull();
    w.matches_zero("a counted record under the mark");
    w.marked = false;
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut [], &[]).expect("rollback");
    w.pull();
    w.matches_zero("rolled back");
    assert_eq!(w.power(3), 5, "the member is back");
}

/// Each header bit that makes every set part of the checksum: a copy (CR
/// 707.2, 613.2a) and the layer dependencies of 613.8a, here power and types
/// (a reader of what an effect writes, with that effect present). A member
/// leaving rebuilds while the bit is set, and is quiet once its record ends.
#[test]
fn a_locked_set_under_a_copy_or_a_layer_dependency_still_rebuilds() {
    for (reader, risky, locked) in [
        (PLAIN, COPYING, NARROW),
        (READS_POWER, PUMP, NARROW),
        (READS_TYPES, TYPER, NARROW),
        // CR 613.8a, 613.1e and 613.1f: a colour or a keyword that another
        // effect writes decides who a reader's scope reaches.
        (READS_COLOURS, NARROW, PUMP),
        (READS_KEYWORD, GIVES_FLYING, NARROW),
    ] {
        let mut w = World::with(reader);
        w.record(1, risky, 1 << 6);
        w.record(0, locked, 0b1_1100);
        assert!(w.pull(), "{risky}: the first pull builds");
        w.matches_zero("open");
        w.leave(3);
        assert!(w.pull(), "{risky}: a member left quietly");
        w.matches_zero("risky");
        w.end(1);
        assert!(w.pull(), "{risky}: the record's end rebuilds");
        w.matches_zero("risky record ended");
        w.leave(2);
        assert!(!w.pull(), "{risky}: quiet again without the bit");
        w.matches_zero("after the risky record");
    }
}

/// The same board with no reader: a power effect alone sets no bit, so the
/// narrow set stays quiet beside it.
#[test]
fn a_power_effect_with_no_reader_leaves_a_locked_set_quiet() {
    let mut w = World::new();
    w.record(1, PUMP, 1 << 6);
    w.record(0, NARROW, 0b1_1100);
    assert!(w.pull());
    w.leave(3);
    assert!(!w.pull(), "no reader, no risky bit");
    w.matches_zero("no reader");
}
