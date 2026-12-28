//! A condition read outside a trigger that sets the controller against the
//! other seats is answered (CR 101.2, 102.2, 611.3a): a cast ban that holds "as
//! long as an opponent has two or more creatures" binds then and only then.
//! Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{Clause, Filter, cmp, patch, sig};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::player_rule::{PlayerRule, ban, kind, whom};
use gx_prog::spell::{Cond, Spell, Timing, cond};
use gx_state::event::Event;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
/// A card with no face, for the decks.
const BLANK: u16 = 1;
/// "Players can't cast creature spells as long as ..."
const WARDEN: u16 = 2;
/// A creature on the battlefield, and a free instant creature card in hand.
const BEAR: u16 = 3;

struct Book {
    ops: [Op; 1],
    rule: [PlayerRule; 1],
    cond: Cond,
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            WARDEN => ty::ENCHANTMENT,
            BEAR => ty::CREATURE,
            _ => 0,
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
        (card == BEAR).then_some(Spell {
            timing: Timing::Instant,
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
    fn player_rules(&self, card: u16, _: u8) -> &[PlayerRule] {
        if card == WARDEN { &self.rule } else { &[] }
    }
    fn repl_cond(&self, card: u16, _: u8, k: u16) -> Option<(&Cond, u16)> {
        (card == WARDEN && k == 0).then_some((&self.cond, 0))
    }
}

/// The casts the first priority holder is offered, with one creature card in
/// its hand, the warden under the control of the seat `owner` places after it,
/// `n4[i]` creatures under the control of the seat `i` places after it, those
/// seats' life totals `life`, and the warden's condition comparing by `c` with
/// `value`.
fn casts(kind_of_cond: u8, n4: [u16; 4], owner: u8, life: [i32; 4], value: i16, c: u8) -> usize {
    let theirs = [n4[1], n4[2], n4[3]];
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
    let filter = filter.with_reads();
    // "A creature you control" on the battlefield, as the compiler writes it.
    let mut field = filter;
    field.clauses[0].patch = patch::CTRL_EQ;
    field.clauses[0].mask |= 0x7F_u128 << sig::ZONE;
    field.clauses[0].want |= u128::from(gx_view::ce::part::zone_bit::BATTLEFIELD) << sig::ZONE;
    let book = Book {
        ops,
        rule: [PlayerRule {
            kind: kind::CANT_CAST | whom::EACH,
            n: ban::encode_cond(0),
            filter,
        }],
        cond: Cond {
            kind: kind_of_cond,
            filter: field.with_reads(),
            cmp: c,
            value,
        },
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
    let mine = dec.seat;
    let mut cards = vec![
        (WARDEN, zone::battlefield(4), (mine + owner) % 4),
        (BEAR, zone::hand(usize::from(mine)), mine),
    ];
    for (i, n) in (1..).zip(theirs) {
        cards.extend((0..n).map(|_| (BEAR, zone::battlefield(4), (mine + i) % 4)));
    }
    cards.extend((0..n4[0]).map(|_| (BEAR, zone::battlefield(4), mine)));
    for (i, l) in life.iter().enumerate() {
        cx.g.seats[(usize::from(mine) + i) % 4].life = *l;
    }
    for (slot, (card, z, seat)) in (300..).zip(cards) {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card));
        let s = cx.emit_with(&ev, &[]).unwrap().slot;
        cx.g.slots[usize::from(s)].set_controller(seat);
    }
    let f = cx.frame(dec.frame).unwrap();
    let count = legal::fill(&mut cx, f, dec.kind);
    (0..count)
        .filter(|&i| class_of(legal::nth(&mut cx, f, dec.kind, i).unwrap()) == class::CAST)
        .count()
}

const L: [i32; 4] = [20; 4];

/// The casts with the warden under the caster's control and a condition that
/// asks for two or more.
fn mine(kind_of_cond: u8, theirs: [u16; 3]) -> usize {
    let n = [0, theirs[0], theirs[1], theirs[2]];
    casts(kind_of_cond, n, 0, L, 2, cmp::GE)
}

/// The casts with the warden under the caster's control and a condition that compares its
/// controller's creatures, the first number, with each opponent's in the way `form` says.
fn standing(form: i16, creatures: [u16; 4]) -> usize {
    casts(cond::OPP_MORE_COUNT, creatures, 0, L, form, 0)
}

/// The warden's controller is not the active player; the active player is one of its opponents.
#[test]
fn the_wardens_controller_is_another_seat() {
    let c = |k, n4, l, v, cm| casts(k, n4, 1, l, v, cm);
    let ge = cmp::GE;
    // its own two creatures are no opponent's
    assert_eq!(c(cond::OPP_COUNT, [0, 2, 0, 0], L, 2, ge), 1);
    // the active player's two are
    assert_eq!(c(cond::OPP_COUNT, [2, 0, 0, 0], L, 2, ge), 0);
    assert_eq!(c(cond::OPP_COUNT, [1, 1, 1, 1], L, 2, ge), 1);
    assert_eq!(c(cond::OPP_MORE_COUNT, [1, 1, 1, 1], L, 0, 0), 1);
    assert_eq!(c(cond::OPP_MORE_COUNT, [2, 1, 0, 0], L, 0, 0), 0);
    assert_eq!(c(cond::OPP_MORE_COUNT, [1, 2, 0, 0], L, 0, 0), 1);
    assert_eq!(c(cond::OPP_MORE_LIFE, [0; 4], [20, 21, 20, 20], 0, 0), 1);
    assert_eq!(c(cond::OPP_MORE_LIFE, [0; 4], [22, 21, 20, 20], 0, 0), 0);
    assert_eq!(c(cond::LIFE, [0; 4], [9, 20, 9, 9], 10, ge), 0);
    assert_eq!(c(cond::LIFE, [0; 4], [20, 9, 20, 20], 10, ge), 1);
    assert_eq!(c(cond::LOWEST_LIFE, [0; 4], [20, 20, 20, 5], 5, cmp::LE), 0);
    assert_eq!(c(cond::LOWEST_LIFE, [0; 4], [20, 20, 20, 6], 5, cmp::LE), 1);
    assert_eq!(c(cond::OPPONENTS, [0; 4], L, 3, ge), 0);
    assert_eq!(c(cond::OPPONENTS, [0; 4], L, 4, ge), 1);
    let p = i16::from(gx_prog::filter::prop::POWER);
    assert_eq!(c(cond::HIGHEST_OF, [1, 1, 0, 0], L, p, 0), 0);
    assert_eq!(c(cond::HIGHEST_OF, [1, 0, 0, 0], L, p, 0), 1);
    // whose turn: the controller's (bit 0 asks yes), never the caster's
    assert_eq!(c(cond::ACTIVE, [0; 4], L, 1, 0), 1);
    assert_eq!(c(cond::ACTIVE, [0; 4], L, 0, 0), 0);
    assert_eq!(c(cond::ACTIVE, [0; 4], L, 3, 0), 0);
    // nothing attacks: no defending player
    assert_eq!(c(cond::DEFENDER_MOST_LIFE, [0; 4], L, 0, 0), 1);
    assert_eq!(c(cond::DEFENDER_COUNT, [0; 4], L, 0, ge), 1);
    assert_eq!(c(cond::DURING_COMBAT, [0; 4], L, 0, 0), 1);
    assert_eq!(c(cond::MONARCH, [0; 4], L, 0, 0), 1);
    assert_eq!(c(cond::CITYS_BLESSING, [0; 4], L, 0, 0), 1);
    assert_eq!(c(cond::MAX_SPEED, [0; 4], L, 0, 0), 1);
}

/// CR 101.2, 102.2, 402.3: one opponent's count, never the table's added up.
#[test]
fn a_ban_that_counts_one_opponents_creatures_binds_while_one_has_enough() {
    assert_eq!(mine(cond::OPP_COUNT, [1, 1, 1]), 1);
    assert_eq!(mine(cond::OPP_COUNT, [0, 2, 0]), 0);
}

/// CR 101.2, 102.2: "an opponent controls more creatures than you"; the
/// controller has none here.
#[test]
fn a_ban_that_asks_who_has_more_is_answered() {
    assert_eq!(standing(cond::AHEAD, [0, 0, 0, 0]), 1);
    assert_eq!(standing(cond::AHEAD, [0, 0, 0, 1]), 0);
}

/// CR 101.2, 102.2: the other three forms, each with one opponent apart from the rest. A ban whose
/// condition holds leaves no cast.
#[test]
fn a_ban_that_asks_how_its_controller_stands_is_answered_in_every_form() {
    // "you control more creatures than an opponent"
    assert_eq!(standing(cond::BEHIND, [1, 1, 1, 1]), 1);
    assert_eq!(standing(cond::BEHIND, [1, 2, 0, 2]), 0);
    // "you control the most creatures or are tied for the most"
    assert_eq!(standing(cond::NONE_AHEAD, [1, 0, 0, 2]), 1);
    assert_eq!(standing(cond::NONE_AHEAD, [1, 0, 0, 1]), 0);
    // "you control more creatures than each opponent"
    assert_eq!(standing(cond::NONE_LEVEL, [1, 0, 0, 1]), 1);
    assert_eq!(standing(cond::NONE_LEVEL, [1, 0, 0, 0]), 0);
}
