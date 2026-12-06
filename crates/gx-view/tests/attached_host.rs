//! Attached-scope static parts keep their host filters (CR 301.5f, 303.4m,
//! 613.6, 702.26b, 704.5n). A part with `Filter { attached: true, .. }` tests
//! the host's walked card types (`types_any`) and controller (`ctl`) after the
//! attached link matches, and skips a phased-out host. After each step the
//! incremental walk equals a full rebuild, at four and eight seats; nothing
//! allocates.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

/// Cards:
/// - 1: 2/2 creature
/// - 2: non-creature artifact
/// - 3: non-creature land
/// - 10: attachment (`attached: true, types_any: CREATURE`): +2/+2 and flying
/// - 11: attachment (`attached: true, ctl: Rel::You`): +2/+2
/// - 12: attachment (`attached: true, types_any: CREATURE, ctl: Rel::You`): +3/+0
/// - 13: attachment (`Filter::ATTACHED`, all-open): +1/+1 and flying
/// - 14: enchantment turning your artifacts into creatures in layer 4
/// - 15: control aura (`Op::Control`, `Filter::ATTACHED`, layer 2)
struct Prog;

const fn st(routine: u16, parts: u8) -> [Static; 1] {
    [Static {
        routine,
        parts,
        zones: 0,
    }]
}

const S10: [Static; 1] = st(10, 2);
const S11: [Static; 1] = st(11, 1);
const S12: [Static; 1] = st(12, 1);
const S13: [Static; 1] = st(13, 2);
const S14: [Static; 1] = st(14, 1);
const S15: [Static; 1] = st(15, 1);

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

const fn attached_filter(types_any: u16, ctl: Rel) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl,
        other: false,
        attached: true,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card);
        match card {
            1 => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            2 => Face {
                types: ARTIFACT,
                name,
                ..Face::default()
            },
            3 => Face {
                types: LAND,
                name,
                ..Face::default()
            },
            10..=13 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            15 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                name,
                ..Face::default()
            },
            _ => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            10 => &S10,
            11 => &S11,
            12 => &S12,
            13 => &S13,
            14 => &S14,
            15 => &S15,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let f_creature = attached_filter(CREATURE, Rel::Any);
        let f_you = attached_filter(0, Rel::You);
        let f_your_creature = attached_filter(CREATURE, Rel::You);
        Some(match (routine, i) {
            (10, 0) => part(layer::L7C, Op::ModPt, 0, 2, 2, f_creature),
            (10, 1) => part(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, f_creature),
            (11, 0) => part(layer::L7C, Op::ModPt, 0, 2, 2, f_you),
            (12, 0) => part(layer::L7C, Op::ModPt, 0, 3, 0, f_your_creature),
            (13, 0) => part(layer::L7C, Op::ModPt, 0, 1, 1, Filter::ATTACHED),
            (13, 1) => part(
                layer::L6,
                Op::AddKeywords,
                kw::FLYING,
                0,
                0,
                Filter::ATTACHED,
            ),
            (14, 0) => part(
                layer::L4,
                Op::AddTypes,
                u64::from(CREATURE),
                0,
                0,
                Filter {
                    self_only: false,
                    types_any: ARTIFACT,
                    ctl: Rel::You,
                    other: false,
                    attached: false,
                },
            ),
            (15, 0) => part(
                layer::L2,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                Filter::ATTACHED,
            ),
            _ => return None,
        })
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
            }

            impl Game {
                fn new() -> Self {
                    Self {
                        g: Box::new(St::EMPTY),
                        d: Box::new(Dv::ZERO),
                        full: Box::new(Dv::ZERO),
                        w: Box::new(Scratch::ZERO),
                    }
                }
                fn em(&mut self, ev: Event) {
                    emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
                        .expect("emit");
                }
                fn create(&mut self, slot: u32, card: u32, owner: u32) {
                    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
                    self.em(
                        Event::zone_move(0, slot, to, Cause::Create).with_b(card | owner << 24),
                    );
                }
                fn leave(&mut self, slot: u16) {
                    let o = self.g.obj(slot).expect("live").to_u32();
                    let to = pack_dest(zone::graveyard(0), Pos::Top);
                    self.em(Event::zone_move(0, o, to, Cause::Effect));
                }
                fn attach(&mut self, att: u16, host: u16) {
                    let a = self.g.obj(att).expect("att live").to_u32();
                    let h = self.g.obj(host).expect("host live").to_u32();
                    self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
                }
                fn unattach(&mut self, att: u16) {
                    let a = self.g.obj(att).expect("att live").to_u32();
                    self.em(Event::new(EventKind::Unattach, 0).with_a(a));
                }
                fn phase_out(&mut self, slot: u16) {
                    let o = self.g.obj(slot).expect("live").to_u32();
                    self.em(Event::new(EventKind::PhaseOut, 0).with_a(o));
                }
                fn phase_in(&mut self, slot: u16) {
                    let o = self.g.obj(slot).expect("live").to_u32();
                    self.em(Event::new(EventKind::PhaseIn, 0).with_a(o));
                }
                /// Pulls `chars` incrementally and from zero, armed, and
                /// requires equal entries (`gen` and `changed` count a
                /// buffer's own history).
                fn pull(&mut self) {
                    *self.full = Dv::ZERO;
                    let armed = gx_alloc::check::arm();
                    chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
                    chars::pull(&*self.g, &mut *self.full, &Prog, &mut *self.w).expect("full");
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
                fn raw_pt(&self, slot: usize) -> (i16, i16) {
                    let e = chars::get(&self.d.view(), slot).expect("an entry");
                    (e.power, e.toughness)
                }
                fn has_flying(&self, slot: usize) -> bool {
                    let e = chars::get(&self.d.view(), slot).expect("an entry");
                    chars::has(&e, kw::FLYING)
                }
            }

            /// CR 301.5f, 613.6: an attached part with `types_any: CREATURE`
            /// does not affect an attached non-creature artifact or land, and
            /// does affect an attached creature.
            #[test]
            fn attached_type_filter_skips_noncreature_hosts() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 2, 0);
                x.create(2, 3, 0);
                x.create(3, 10, 0);
                x.attach(3, 1);
                x.pull();
                assert_eq!(x.raw_pt(1), (0, 0), "non-creature artifact gets no pump");
                assert!(!x.has_flying(1), "non-creature artifact gets no keyword");

                x.attach(3, 2);
                x.pull();
                assert_eq!(x.raw_pt(2), (0, 0), "non-creature land gets no pump");
                assert!(!x.has_flying(2), "non-creature land gets no keyword");

                x.attach(3, 0);
                x.pull();
                assert_eq!(x.raw_pt(0), (4, 4), "attached creature gets +2/+2");
                assert!(x.has_flying(0), "attached creature gets flying");

                x.unattach(3);
                x.pull();
                assert_eq!(x.raw_pt(0), (2, 2), "unattached creature returns to base");
                assert!(!x.has_flying(0), "unattached creature loses flying");
            }

            /// CR 301.5f, 613.1d, 613.6: an attached host gaining or losing
            /// the required card type in layer 4 enters and leaves the part's
            /// scope on the walked values.
            #[test]
            fn attached_type_filter_follows_layer_four_type_change() {
                let mut x = Game::new();
                x.create(0, 2, 0);
                x.create(1, 10, 0);
                x.attach(1, 0);
                x.pull();
                assert_eq!(x.raw_pt(0), (0, 0));
                assert!(!x.has_flying(0));

                x.create(2, 14, 0);
                x.pull();
                assert_eq!(x.raw_pt(0), (2, 2), "animated artifact gets +2/+2");
                assert!(x.has_flying(0), "animated artifact gets flying");

                x.leave(2);
                x.pull();
                assert_eq!(x.raw_pt(0), (0, 0), "plain artifact again gets no pump");
                assert!(!x.has_flying(0), "plain artifact again gets no keyword");
            }

            /// CR 301.5f, 303.4m, 613.1b, 613.6: an attached part with
            /// `ctl: Rel::You` does not affect a host controlled by another
            /// seat, whether `types_any` is open or set, and follows layer-2
            /// control changes on either the host or the attachment.
            #[test]
            fn attached_controller_filter_checks_host_controller() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 1, 1);
                x.create(2, 11, 0);
                x.create(3, 12, 0);
                x.attach(2, 1);
                x.attach(3, 1);
                x.pull();
                assert_eq!(
                    x.raw_pt(1),
                    (2, 2),
                    "other seat's host gets neither ctl: Rel::You part"
                );

                x.create(4, 15, 0);
                x.attach(4, 1);
                x.pull();
                assert_eq!(
                    x.raw_pt(1),
                    (7, 4),
                    "taking control of the host in layer 2 satisfies both parts"
                );

                x.leave(4);
                x.pull();
                assert_eq!(x.raw_pt(1), (2, 2), "losing control drops both parts");

                x.attach(2, 0);
                x.pull();
                assert_eq!(x.raw_pt(0), (4, 4), "own host gets +2/+2");

                x.create(5, 15, 1);
                x.attach(5, 2);
                x.pull();
                assert_eq!(
                    x.raw_pt(0),
                    (2, 2),
                    "another seat taking control of the attachment drops its pump"
                );

                x.leave(5);
                x.pull();
                assert_eq!(x.raw_pt(0), (4, 4), "regaining the attachment restores +2/+2");
            }

            /// CR 702.26b, 301.5f, 303.4m: a phased-out attached host is not
            /// on the battlefield and receives no change from attached parts,
            /// filtered or all-open.
            #[test]
            fn phased_out_attached_host_is_not_affected() {
                let mut x = Game::new();
                x.create(0, 1, 0);
                x.create(1, 10, 0);
                x.create(2, 13, 0);
                x.attach(1, 0);
                x.attach(2, 0);
                x.pull();
                assert_eq!(x.raw_pt(0), (5, 5), "both attached parts apply");
                assert!(x.has_flying(0));

                x.phase_out(0);
                x.pull();
                assert_eq!(
                    x.raw_pt(0),
                    (2, 2),
                    "phased-out host gets no attached pump"
                );
                assert!(!x.has_flying(0), "phased-out host gets no attached keyword");

                x.phase_in(0);
                x.pull();
                assert_eq!(x.raw_pt(0), (5, 5), "phased-in host regains both parts");
                assert!(x.has_flying(0));
            }
        }
    };
}

suite!(n4, four);
suite!(n8, eight);
