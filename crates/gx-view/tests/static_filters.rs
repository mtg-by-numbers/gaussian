//! A static whose scope needs a filter atom past the layer walk's five
//! tests (06 "Static scopes"; CR 611.3a, 613.6). The part carries a program
//! filter, tested against the entry as the layers stand: a subtype lord
//! follows a layer-4 change and a copy, a colour anthem follows a layer-5
//! change, and a keyword pump sees a layer-6 grant (CR 613.1f before
//! 613.4c). After each step the incremental walk equals a full rebuild, at
//! four and eight seats; nothing allocates.

gx_alloc::install!();

use gx_prog::filter::{self as pf, Atom, Clause, atom, cmp, sig};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, copy_val, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
const WHITE: u8 = 1;
const GREEN: u8 = 1 << 4;
/// The subtype id the lord reads.
const ELF: u16 = 1;
/// The copy effect's routine (part 0: sublayer 1a).
const COPY: u16 = 105;

/// Cards: 1 a green 1/1 Elf; 3 a green 1/1 with no subtype; 10 a white 1/1;
/// 2 a green 1/1 lord.
/// Statics, each an enchantment but the lord: 2 a lord (other creatures with the Elf
/// subtype get +1/+1); 4 gives creatures you control the Elf subtype
/// (layer 4); 5 a white anthem (white creatures get +1/+1); 6 makes
/// creatures you control white (layer 5); 8 grants creatures you control
/// flying (layer 6); 9 creatures with flying get +2/+0 (layer 7c).
struct Prog {
    filters: [(u16, pf::Filter); 3],
}

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const S2: [Static; 1] = st(2);
const S4: [Static; 1] = st(4);
const S5: [Static; 1] = st(5);
const S6: [Static; 1] = st(6);
const S8: [Static; 1] = st(8);
const S9: [Static; 1] = st(9);

const fn part(layer: u8, op: Op, arg: u64, p: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg,
        p,
        t: if p == 2 { 0 } else { p },
        from_regs: false,
        cda: false,
        filter,
    }
}

const fn creatures(ctl: Rel, other: bool) -> Filter {
    Filter {
        self_only: false,
        types_any: CREATURE,
        ctl,
        other,
        attached: false,
    }
}

/// The filter "the signature has `bits` of `field`".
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

/// The filter "has subtype `id`".
fn has_subtype(id: i16) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: id,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

impl Prog {
    fn new() -> Self {
        Self {
            filters: [
                (2, has_subtype(ELF as i16)),
                (5, sig_has(sig::COLOURS, u128::from(WHITE))),
                (9, sig_has(sig::KEYWORDS, u128::from(kw::FLYING))),
            ],
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, colours) = match card {
            1..=3 => (CREATURE, GREEN),
            10 => (CREATURE, WHITE),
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
    fn subtypes(&self, card: u16, _: u8) -> pf::Subtypes {
        if card == 1 { [ELF, 0, 0, 0] } else { [0; 4] }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            2 => &S2,
            4 => &S4,
            5 => &S5,
            6 => &S6,
            8 => &S8,
            9 => &S9,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (i == 0).then_some(())?;
        Some(match routine {
            2 => part(layer::L7C, Op::ModPt, 0, 1, creatures(Rel::Any, true)),
            4 => part(
                layer::L4,
                Op::AddSubtypes,
                u64::from(ELF),
                0,
                creatures(Rel::You, false),
            ),
            5 => part(layer::L7C, Op::ModPt, 0, 1, creatures(Rel::Any, false)),
            6 => part(
                layer::L5,
                Op::AddColors,
                u64::from(WHITE),
                0,
                creatures(Rel::You, false),
            ),
            8 => part(
                layer::L6,
                Op::AddKeywords,
                kw::FLYING,
                0,
                creatures(Rel::You, false),
            ),
            9 => Part {
                t: 0,
                ..part(layer::L7C, Op::ModPt, 0, 2, creatures(Rel::Any, false))
            },
            COPY => Part {
                layer: layer::L1A,
                op: Op::Copy,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            },
            _ => return None,
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        let i = self.filters.iter().position(|f| f.0 == routine)?;
        (part == 0).then(|| self.filters.get(i).map(|f| &f.1))?
    }
}

macro_rules! suite {
    ($m:ident, $modname:ident) => {
        mod $modname {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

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
                fn em(&mut self, ev: Event, payload: &[u16]) {
                    emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, payload)
                        .expect("emit");
                }
                fn create(&mut self, slot: u32, card: u32, owner: u32) {
                    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                    self.em(
                        Event::zone_move(0, slot, to, Cause::Create).with_b(card | owner << 24),
                        &[],
                    );
                }
                fn leave(&mut self, slot: u16) {
                    let o = self.g.obj(slot).expect("live").to_u32();
                    let to = pack_dest(zone::graveyard(0), Pos::Top);
                    self.em(Event::zone_move(0, o, to, Cause::Effect), &[]);
                }
                /// Slot `slot` becomes a copy of `card` (CR 707.2, 613.2a).
                fn copy(&mut self, slot: u16, card: u16) {
                    let obj = self.g.obj(slot).expect("live").to_u32();
                    let mut r = CeRecord {
                        src: obj,
                        scope: obj,
                        routine: COPY,
                        regs: copy_val::to_regs(copy_val::pack(card, 0, 0)),
                        dur_kind: dur::END_OF_TURN,
                        ..CeRecord::ZERO
                    };
                    r.set_flags(ce_flag::LOCKED);
                    let mut payload = [0u16; RECORD_WORDS];
                    assert!(record_to_words(&r, &mut payload));
                    self.em(Event::new(EventKind::CeAdd, 0).with_c(0), &payload);
                }
                /// Pulls `chars` incrementally and from zero, armed, and
                /// requires equal entries (`gen` and `changed` count a
                /// buffer's own history).
                fn pull(&mut self) {
                    *self.full = Dv::ZERO;
                    let armed = gx_alloc::check::arm();
                    chars::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w).expect("chars");
                    chars::pull(&*self.g, &mut *self.full, &self.p, &mut *self.w).expect("full");
                    assert_eq!(armed.disarm(), 0, "a pull allocated");
                    for s in 0..S {
                        let (a, b) = (self.entry(&self.d, s), self.entry(&self.full, s));
                        assert_eq!(a, b, "slot {s}: incremental differs from a rebuild");
                    }
                }
                fn entry(&self, d: &Dv, s: usize) -> ChEntry {
                    let mut e = chars::get(&d.view(), s).unwrap_or(ChEntry::ZERO);
                    (e.r#gen, e.changed) = (0, 0);
                    e
                }
                fn power(&self, slot: usize) -> i16 {
                    chars::get(&self.d.view(), slot).expect("an entry").power
                }
            }

            /// CR 205.3, 611.3a: a lord over a subtype pumps a creature that
            /// has it and not one that does not, nor itself.
            #[test]
            fn a_subtype_lord_pumps_only_that_subtype() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 3, 0);
                x.create(2, 2, 0);
                x.pull();
                assert_eq!(
                    (x.power(0), x.power(1), x.power(2)),
                    (2, 1, 1),
                    "the Elf gets +1/+1; the other creature and the lord do not"
                );
                x.leave(2);
                x.pull();
                assert_eq!(x.power(0), 1, "the lord left");
            }

            /// CR 613.1d, 613.6: a layer-4 subtype change makes a creature a
            /// member at the next refresh, and ends with its source.
            #[test]
            fn a_layer_four_subtype_change_moves_membership() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 3, 0);
                x.create(2, 2, 0);
                x.pull();
                assert_eq!(x.power(1), 1);
                x.create(3, 4, 0);
                x.pull();
                assert_eq!(x.power(1), 2, "it gained the subtype in layer 4");
                assert_eq!(x.power(2), 1, "the lord is not its own member");
                assert_eq!(x.power(0), 2);
                x.leave(3);
                x.pull();
                assert_eq!(x.power(1), 1, "the subtype went with the effect");
            }

            /// CR 707.2, 613.2a: a copy of an Elf has the subtype.
            #[test]
            fn a_copy_of_an_elf_is_a_member() {
                let mut x = Game::new();
                x.create(0, 3, 0);
                x.create(1, 2, 0);
                x.pull();
                assert_eq!(x.power(0), 1);
                x.copy(0, 1);
                x.pull();
                assert_eq!(x.power(0), 2, "a copy of an Elf is pumped");
                x.em(Event::new(EventKind::CeEnd, 0).with_c(0), &[]);
                x.pull();
                assert_eq!(x.power(0), 1, "the copy ended");
            }

            /// CR 613.1e, 613.4c: a colour anthem follows a layer-5 change.
            #[test]
            fn a_colour_anthem_follows_a_colour_change() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 10, 0);
                x.create(2, 5, 0);
                x.pull();
                assert_eq!((x.power(0), x.power(1)), (1, 2), "white only");
                x.create(3, 6, 0);
                x.pull();
                assert_eq!(x.power(0), 2, "made white in layer 5");
                x.leave(3);
                x.pull();
                assert_eq!(x.power(0), 1);
            }

            /// CR 613.1f before 613.4c: a pump for flying creatures sees a
            /// keyword granted in layer 6, whichever came first.
            #[test]
            fn a_keyword_pump_sees_a_layer_six_grant() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 9, 0);
                x.pull();
                assert_eq!(x.power(0), 1, "no flying yet");
                x.create(2, 8, 0);
                x.pull();
                assert_eq!(x.power(0), 3, "flying granted in layer 6, +2 in 7c");
                x.leave(2);
                x.pull();
                assert_eq!(x.power(0), 1);
            }
        }
    };
}

suite!(n4, four);
suite!(n8, eight);
