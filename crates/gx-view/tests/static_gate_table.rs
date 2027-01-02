//! Exhaustive 0..=255 table proof for static ability condition codes (CR 611.3a):
//! pins `active`, `gx_compile::statics::cond::negatable`, `gx-view`'s walk-time
//! negation (`Walk::turned`) with and without `NOT`, and that every `When::Walk`
//! code has an arm in `chars::Walk::cond_holds_plain`.

gx_alloc::install!();

use std::sync::OnceLock;

use gx_compile::layout::types;
use gx_compile::statics::cond as compile_cond;
use gx_prog::cond_tree::{Node, Tree};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond, zone_bit};
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

const SRC_CARD: u16 = 1;
const ONE_STATIC: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

struct OneGate {
    code: u8,
    arg: (u16, u8),
    leaves: [static_cond::Leaf; 1],
}

impl OneGate {
    fn new(code: u8, arg: (u16, u8)) -> Self {
        let leaf = static_cond::Leaf {
            code: static_cond::CONTROLS_AT_LEAST,
            arg: (arg.0, 1),
            filter: None,
        };
        Self {
            code,
            arg,
            leaves: [leaf],
        }
    }
}

impl Program for OneGate {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: types::CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == SRC_CARD && face == 0 {
            &ONE_STATIC
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 1 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn has_dynamic_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == SRC_CARD && face == 0 && i == 0 {
            self.code
        } else {
            static_cond::NONE
        }
    }

    fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
        if card == SRC_CARD && face == 0 && i == 0 {
            self.arg
        } else {
            (0, 0)
        }
    }

    /// The tree of a compound static: one leaf, "you control at least one" of `arg`'s type.
    fn static_cond_tree(&self, _: u16, _: u8, _: u8) -> Option<static_cond::Compound<'_>> {
        static TREE: OnceLock<Option<Tree>> = OnceLock::new();
        let tree = TREE.get_or_init(|| Tree::new(&[Node::Leaf(0)])).as_ref()?;
        (self.code == static_cond::COMPOUND).then_some(static_cond::Compound {
            tree,
            leaves: &self.leaves,
        })
    }

    fn tally_reads(&self) -> u64 {
        u64::MAX
    }
}

fn power_with(seat: u8, code: u8, arg: (u16, u8)) -> i16 {
    let mut st = Box::new(St::EMPTY);
    let mut dv = Box::new(Dv::ZERO);
    let mut sc = Box::new(Scratch::ZERO);
    let create = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(N), Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(SRC_CARD) | (u32::from(seat) << 24));
    emit::<NoJournal, (), St>(&mut st, &mut dv, &mut (), &create, &[]).expect("create");
    let prog = OneGate::new(code, arg);
    chars::pull(&*st, &mut *dv, &prog, &mut *sc).expect("chars");
    chars::get(&dv.view(), 0).expect("slot 0").power
}

const fn expected_negatable(code: u8) -> bool {
    use static_cond as sc;
    matches!(
        code,
        sc::CITYS_BLESSING
            | sc::CONTROLS_AT_LEAST
            | sc::COUNTER_KINDS_AMONG
            | sc::LIFE_AT_LEAST
            | sc::HAS_DESIGNATION
            | sc::DUNGEONS_DONE
            | sc::LIFE_OVER_START
            | sc::DURING_YOUR_TURN
            | sc::DURING_STEP
            | sc::YARD_AT_LEAST
            | sc::TURN_HISTORY
            | sc::SOURCE_MATCHES
            | sc::YARD_TYPES_AT_LEAST
            | sc::HAND_AT_LEAST
            | sc::EXILE_AT_LEAST
            | sc::LIBRARY_AT_LEAST
            | sc::UNSPENT_AT_LEAST
            | sc::YARD_SUBTYPE_AT_LEAST
            | sc::DEVOTION_AT_LEAST
            | sc::COLOURS_AMONG
    )
}

#[test]
fn every_code_active_and_negation_match_table() {
    for code in 0..=u8::MAX {
        assert_eq!(
            compile_cond::negatable(code),
            expected_negatable(code),
            "compile negatable({code})"
        );
        for monarch in [false, true] {
            for blessed in [false, true] {
                let want = match code {
                    static_cond::MONARCH => monarch,
                    static_cond::TEN_PERMANENTS => false,
                    static_cond::CITYS_BLESSING => blessed,
                    _ => true,
                };
                assert_eq!(
                    static_cond::active(code, monarch, blessed),
                    want,
                    "active({code}, {monarch}, {blessed})"
                );
            }
        }
        let plain = power_with(0, code, (0, 0));
        let negated = power_with(0, code, (0, static_cond::NOT));
        assert_eq!(
            plain != negated,
            expected_negatable(code),
            "view turned({code}): plain={plain}, negated={negated}"
        );
    }
}

/// Every `When::Walk` code must be decided in `chars::Walk::cond_holds_plain`
/// rather than falling through to `_ => true`.
#[test]
fn every_walk_code_is_decided_in_scope() {
    for code in 0..=u8::MAX {
        if matches!(static_cond::gate(code).when, static_cond::When::Walk) {
            // The first word of a life row is its form, not a type: at least 1 over the start.
            let word = match code {
                static_cond::LIFE_OVER_START => 0,
                _ => types::ARTIFACT,
            };
            assert_eq!(
                power_with(1, code, (word, 1)),
                1,
                "walk code {code} fell through to holds"
            );
        }
    }
}

/// What a permanent that enters is asked (CR 614.12): the answer of `chars::entered::holds` for a
/// creature of seat 0 in slot 0, on a board with nothing else.
fn asked_as_it_enters(code: u8, arg: (u16, u8)) -> Option<bool> {
    let mut st = Box::new(St::EMPTY);
    let mut dv = Box::new(Dv::ZERO);
    let mut sc = Box::new(Scratch::ZERO);
    let prog = OneGate::new(code, arg);
    chars::pull(&*st, &mut *dv, &prog, &mut *sc).expect("chars");
    st.header.seat_fields[0] = 2;
    let mut entry = chars::as_on_battlefield(chars::value_entry(&prog, u32::from(SRC_CARD)));
    entry.set_controller(0);
    let it = chars::entered::Entered {
        obj: 1 << 16,
        entry,
        commander: false,
        facts: 0,
        counters: &|_| 0,
    };
    chars::entered::holds(&st.facts(), &prog, &dv.view(), &it, (SRC_CARD, 0, 0))
}

/// No kind of condition falls through as a permanent enters: the table says of each code whether it
/// can be asked, `gx-compile` refuses the others, and each that can be asked has an answer, which
/// its negation turns round.
#[test]
fn every_code_a_permanent_is_asked_as_it_enters_is_answered() {
    for code in 0..=u8::MAX {
        let g = static_cond::gate(code);
        let plain = asked_as_it_enters(code, (0, 1));
        assert_eq!(plain.is_some(), g.enters, "code {code}: {plain:?}");
        if g.enters && g.negatable {
            let turned = asked_as_it_enters(code, (0, 1 | static_cond::NOT));
            assert_eq!(turned, plain.map(|x| !x), "the negation of code {code}");
        }
    }
}

/// It does not count itself (CR 614.12): what decides how it enters is considered before it is there.
#[test]
fn a_permanent_that_enters_does_not_count_itself() {
    let got = asked_as_it_enters(static_cond::CONTROLS_AT_LEAST, (types::CREATURE, 1));
    assert_eq!(got, Some(false), "no creature is on the battlefield");
}
