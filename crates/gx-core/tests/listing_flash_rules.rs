//! One legal listing looks for "as though it had flash" permissions once,
//! however many sorcery-timed cards the hand holds (CR 601.3e, 702.8a): the
//! listing writes nothing, so every card meets the same permanents, and only
//! the filter test is its own. Invented cards only; zero allocations.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::player_rule::{PlayerRule, kind};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::Event;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
/// A card with no face, for the decks.
const BLANK: u16 = 1;
/// "You may cast creature spells as though they had flash."
const PERMIT: u16 = 2;
/// A permanent with no rule: each walk over the battlefield asks it once.
const IDLE: u16 = 3;
/// Free creature cards without flash, all different.
const COVERED: u16 = 100;
/// Free artifact cards without flash, all different.
const OTHERS: u16 = 200;

struct Book {
    ops: [Op; 1],
    rule: [PlayerRule; 1],
    /// Times [`IDLE`] was asked for its rules.
    walks: Cell<u32>,
    /// Whether the program has play permissions (`Program::has_play_permits`).
    plays: bool,
    /// Whether the program says it has casting records (`Program::has_casting`).
    casting: bool,
    /// Whether the program has a rule that grants flash (`Program::has_flash_for`).
    grants: bool,
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            BLANK => 0,
            PERMIT | IDLE => ty::ENCHANTMENT,
            COVERED..OTHERS => ty::CREATURE,
            _ => ty::ARTIFACT,
        };
        Face {
            types,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card >= COVERED).then_some(Spell {
            timing: Timing::Sorcery,
            ops: &self.ops,
            routine: card,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn has_player_rules(&self) -> bool {
        true
    }
    fn has_flash_for(&self) -> bool {
        self.grants
    }
    /// Kept, as a real program does: no rule of this one forbids a cast (CR
    /// 601.3), so a listing makes no walk for one.
    fn rare(&self) -> u32 {
        gx_prog::rare::STATE
    }
    fn has_play_permits(&self) -> bool {
        self.plays
    }
    fn has_casting(&self) -> bool {
        self.casting
    }
    fn player_rules(&self, card: u16, _: u8) -> &[PlayerRule] {
        self.walks.update(|n| n + u32::from(card == IDLE));
        if card == PERMIT { &self.rule } else { &[] }
    }
}

/// Lists once at an upkeep, where no sorcery-timed card may be cast, with `n`
/// creature and `n` artifact cards in hand, the idle permanent and perhaps the
/// permit on the battlefield: the walks for permissions, and the casts listed
/// as (creatures, artifacts).
fn list_once(permit: bool, n: u16) -> (u32, (usize, usize)) {
    list_once_with((kind::FLASH_FOR, false), permit, n)
}

/// [`list_once`] with the permit's rule of kind `rule` over creature cards, in
/// a program that has casting records or none.
fn list_once_with((rule, casting): (u8, bool), permit: bool, n: u16) -> (u32, (usize, usize)) {
    list_once_grants((rule, casting, true), permit, n)
}

/// [`list_once_with`] in a program that says it has a rule that grants flash,
/// or says it has none.
fn list_once_grants(
    (rule, casting, grants): (u8, bool, bool),
    permit: bool,
    n: u16,
) -> (u32, (usize, usize)) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut ops) = (Box::new(Scratch::ZERO), [Op::ZERO; 1]);
    assemble("RET", &mut ops).unwrap();
    let mut filter = Filter::ANY;
    let creature = u128::from(ty::CREATURE) << sig::TYPES;
    filter.clauses[0] = Clause {
        mask: creature,
        want: creature,
        ..Clause::default()
    };
    filter.n = 1;
    let book = Book {
        ops,
        rule: [PlayerRule {
            kind: rule,
            n: 0,
            filter: filter.with_reads(),
        }],
        walks: Cell::new(0),
        plays: kind::is_permit(rule),
        casting,
        grants,
    };
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    let decks = [&[BLANK; 20][..]; 4];
    let setup = game::Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    game::start(&mut cx, &setup).unwrap();
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else {
            panic!("{o:?}")
        };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (field, hand) = (
        zone::battlefield(4),
        zone::hand(usize::from(dec.seat)),
    );
    let cards = [(IDLE, field)]
        .into_iter()
        .chain(permit.then_some((PERMIT, field)))
        .chain((0..n).flat_map(|k| [(COVERED + k, hand), (OTHERS + k, hand)]));
    for (slot, (card, z)) in (300..).zip(cards) {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card));
        let s = cx.emit_with(&ev, &[]).unwrap().slot;
        cx.g.slots[usize::from(s)].set_controller(dec.seat);
    }
    book.walks.set(0);
    let f = cx.frame(dec.frame).unwrap();
    let armed = gx_alloc::check::arm();
    let count = legal::fill(&mut cx, f, dec.kind);
    assert_eq!(armed.disarm(), 0);
    let walks = book.walks.get();
    let (mut creatures, mut artifacts) = (0, 0);
    for i in 0..count {
        let c = legal::nth(&mut cx, f, dec.kind, i).unwrap();
        if class_of(c) == class::CAST {
            let legal::operand::Action::Cast { slot, .. } = legal::operand::decode(c) else {
                panic!("a cast code that is no cast: {c}")
            };
            let card = cx.g.slots[usize::from(slot)].card;
            *(if card < OTHERS {
                &mut creatures
            } else {
                &mut artifacts
            }) += 1;
        }
    }
    (walks, (creatures, artifacts))
}

/// CR 601.3e, 702.8a: the walks of a listing do not grow with the hand, with
/// the permission on the battlefield or without it, and each card still has
/// its own answer.
#[test]
fn a_listing_looks_for_flash_permissions_once() {
    for (permit, n, casts) in [
        (false, 1, (0, 0)),
        (false, 5, (0, 0)),
        (true, 1, (1, 0)),
        (true, 5, (5, 0)),
    ] {
        assert_eq!(list_once(permit, n), (1, casts), "permit {permit}, {n} each");
    }
}

/// CR 601.3, 609.4b: the play permissions come from the same walk, however many
/// cards ask, and whether the permission is on the battlefield or not. The casts
/// by another way and the printed ones are two listings: in a program with
/// casting records the first hands its walk to the second, in one without them
/// each makes its own.
#[test]
fn a_listing_looks_for_play_permissions_once() {
    for rule in [kind::SPEND_ANY_TYPE, kind::CAST_FROM_HAND_FREE] {
        for (casting, want) in [(true, 1), (false, 2)] {
            for (permit, n) in [(false, 1), (false, 5), (true, 1), (true, 5)] {
                let (walks, casts) = list_once_with((rule, casting), permit, n);
                let at = format!("rule {rule}, casting {casting}, permit {permit}, {n} each");
                assert_eq!((walks, casts), (want, (0, 0)), "{at}");
            }
        }
    }
}

/// CR 601.3e: a program with player rules but none that grants flash is asked
/// no permanent's rules at a sorcery-timed card outside its window, and
/// offers no cast; one with such a rule asks and still offers the casts.
#[test]
fn a_program_with_no_flash_rule_asks_no_permanent() {
    for (permit, n) in [(false, 1), (false, 5), (true, 5)] {
        let none = list_once_grants((kind::EXTRA_LANDS, false, false), permit, n);
        assert_eq!(none, (0, (0, 0)), "no rule, permit {permit}, {n} each");
    }
    let some = list_once_grants((kind::FLASH_FOR, false, true), true, 5);
    assert_eq!(some, (1, (5, 0)));
}
