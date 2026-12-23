//! Mana abilities whose costs take graveyard cards or put cards there, beside
//! casts that need those cards too (CR 118.3, 601.2g-h, 701.61a, 702.138a;
//! #6480, #6529): a card a mana ability's own sacrifice puts into the
//! graveyard may pay an escape exile; a source whose graveyard leg has no card
//! left may be tapped for another source's cost; a forage leg's cards are each
//! spent once beside every other graveyard exile. Invented cards only; zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::control::activate::operand;
use gx_core::control::question;
use gx_core::judge::{Answer, Plan, Yield, judge};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::costmod::{self, CostMod};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Spell, Target, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, zone_bit};
use gx_view::repl_index::stub;

const FILL: u16 = 1;
/// A sorcery with escape: `{R}{R}` and the exile of two other graveyard cards.
const ESC: u16 = 2;
/// An artifact: "{T}, exile a card from your graveyard: add {R}".
const URN: u16 = 3;
/// A vanilla creature card.
const BODY: u16 = 4;
/// A creature: "{T}, sacrifice this: add {R}".
const SAC: u16 = 5;
/// [`SAC`], put onto the battlefield as a token.
const SAC_TOKEN: u16 = 6;
/// An artifact: "{T}, tap an untapped artifact you control: add {R}".
const HELPER: u16 = 7;
/// A creature: "{T}, forage: add {R}{R}"; its Food is an enchantment here.
const FORAGER: u16 = 8;
/// An enchantment: the forage leg's Food.
const FOOD: u16 = 9;
/// A sorcery costing `{R}{R}{R}`.
const TRIPLE: u16 = 10;
/// A land: "{T}: add {R}".
const PEAK: u16 = 11;
/// A sorcery with delve costing `{4}{R}`.
const DELVER: u16 = 12;
/// [`SAC`], owned by another seat.
const SAC_THEIRS: u16 = 13;
/// A creature: "{T}, exile this: add {R}".
const EXILED: u16 = 14;
/// A land: "Add {R}" and "Add {R}", with one limit of once each turn, and [`URN`]'s ability between.
const ONCE: u16 = 15;
/// A land: "Add {R}" and "{1}: Add {R}{R}", with one limit of once each turn.
const ONCE_COSTS: u16 = 16;
/// An artifact: "{T}, sacrifice a permanent: add {R}".
const OUTLET: u16 = 17;
/// A creature: a spell costs {1} more for each creature it targets.
const TAXER: u16 = 18;
/// A sorcery with delve costing `{R}` and the sacrifice of a creature, with a target creature.
const RITE: u16 = 19;
/// [`RITE`] without delve.
const DRY: u16 = 20;
/// [`RITE`] without the sacrifice.
const FREE: u16 = 21;

const fn leg_of(kind: u8, n: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
const ANY_CARD: [Leg; 1] = [leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 1, 0)];
const ITSELF: [Leg; 1] = [leg_of(leg::SACRIFICE_SELF, 1, 0)];
const AWAY: [Leg; 1] = [leg_of(spell_legs::MOVE_SELF_EXILE, 1, 0)];
const ONCE_A_TURN: [Leg; 1] = [leg_of(leg::ONCE_PER_TURN, 2, 0)];
const A_PERMANENT: [Leg; 1] = [leg_of(leg::SACRIFICE, 1, 0)];
const AN_ARTIFACT: [Leg; 1] = [leg_of(leg::TAP_UNTAPPED, 1, ty::ARTIFACT)];
const FORAGE: [Leg; 1] = [leg_of(spell_legs::FORAGE, 3, ty::ENCHANTMENT)];
const ESCAPE: [Casting; 1] = [Casting {
    flags: flag::ESCAPE,
    pips: [0, 0, 0, 2, 0, 0, 0, 0],
    alt: leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 2, 0),
    ..Casting::NONE
}];
const DELVE: [Casting; 1] = [Casting {
    flags: flag::DELVE,
    pips: [0, 0, 0, 0, 0, 0, 0, 1],
    ..Casting::NONE
}];
const RITE_COSTS: [Casting; 2] = [DELVE[0], Casting { flags: flag::ADDITIONAL, alt: leg_of(leg::SACRIFICE, 1, ty::CREATURE), ..Casting::NONE }];
const TAX: [CostMod; 1] = [CostMod { flags: costmod::flag::YOU | costmod::flag::INCREASE | costmod::flag::TARGETING, pips: [0, 0, 0, 0, 0, 0, 0, 1], ..CostMod::NONE }];
const A_CREATURE: [Target; 1] = [Target::plain(zone_bit::BATTLEFIELD, ty::CREATURE, false)];
const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];
const TWO_RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 2)];

struct Book([Op; 2]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            URN | HELPER | OUTLET => ty::ARTIFACT,
            BODY | SAC | SAC_TOKEN | SAC_THEIRS | EXILED | FORAGER | TAXER => ty::CREATURE,
            FOOD => ty::ENCHANTMENT,
            ESC | TRIPLE | DELVER | RITE | DRY | FREE => ty::SORCERY,
            PEAK | ONCE | ONCE_COSTS => ty::LAND,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            ESC => &ESCAPE,
            DELVER => &DELVE,
            RITE => &RITE_COSTS,
            DRY => &RITE_COSTS[1..],
            FREE => &DELVE,
            _ => &[],
        }
    }
    fn has_hand_stack_reads(&self) -> bool {
        false
    }
    fn has_cost_mods(&self) -> bool {
        true
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        if card == TAXER { &TAX } else { &[] }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        // The escape card's printed cost no board here pays.
        let cost = match c {
            ESC => [0, 0, 0, 0, 0, 0, 0, 9],
            TRIPLE => [0, 0, 0, 3, 0, 0, 0, 0],
            DELVER => [0, 0, 0, 1, 0, 0, 0, 4],
            RITE | DRY | FREE => [0, 0, 0, 1, 0, 0, 0, 0],
            _ => return None,
        };
        let mut s = Spell::EMPTY;
        s.cost = cost;
        s.targets = if c >= RITE { &A_CREATURE } else { &[] };
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, c);
        Some(s)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let r = r.checked_sub(100)?;
        self.ability(r % 100, 0, (r / 100) as u8)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (costs, made): (&'static [Leg], &'static [u32]) = match (card, i) {
            (URN, 0) => (&ANY_CARD, &RED),
            (SAC | SAC_TOKEN | SAC_THEIRS, 0) => (&ITSELF, &RED),
            (EXILED, 0) => (&AWAY, &RED),
            (OUTLET, 0) => (&A_PERMANENT, &RED),
            (HELPER, 0) => (&AN_ARTIFACT, &RED),
            (FORAGER, 0) => (&FORAGE, &TWO_RED),
            (PEAK, 0) => (&[], &RED),
            (ONCE, 0 | 2) | (ONCE_COSTS, 0) => (&ONCE_A_TURN, &RED),
            (ONCE, 1) => (&ANY_CARD, &RED),
            (ONCE_COSTS, 1) => (&ONCE_A_TURN, &TWO_RED),
            _ => return None,
        };
        let mut a = Ability::default();
        let tap = card != ONCE_COSTS && (card, i % 2) != (ONCE, 0);
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        a.cost[GENERIC] = u8::from((card, i) == (ONCE_COSTS, 1));
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, 100 + card + 100 * u16::from(i));
        Some(a)
    }
}

type St = n4::Store;

/// Whether seat 0's first priority lists a cast, with `bf` on its battlefield
/// (owned by it; [`SAC_TOKEN`] a token), `hand` in its hand and `gy` in its
/// graveyard, each in slot order.
fn listed(bf: &[u16], hand: &[u16], gy: &[u16]) -> bool {
    run(bf, hand, gy, Until::Listed).0
}

/// Whether the window offered [`SAC`]'s ability, and the zones of [`ESC`],
/// [`BODY`] and [`SAC`] once the cast is on the stack ([`run`]).
type Paid = (bool, [Vec<u8>; 3]);

/// How far [`run`] plays: to the listing, to the first payment window, or to the end of the cast.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    Listed,
    /// So many cards leave the graveyard there.
    Window(usize),
    Cast,
}

/// [`listed`], and past [`Until::Listed`] the first listed cast played through its
/// payment window: a [`SAC`] mana ability first when the window offers one,
/// then any other, then `DONE`, and each card choice's first option. With [`Until::Window`]
/// cards leave the graveyard at the first window, and the judge's answer to
/// that payment is the end. Gives
/// whether the window offered [`SAC`]'s ability and, once the caster has
/// priority again, the zones of the cards [`ESC`], [`BODY`] and [`SAC`] are in.
fn run(bf: &[u16], hand: &[u16], gy: &[u16], until: Until) -> (bool, Option<Paid>, Option<Answer>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let (book, decks) = (Book(add), [&[FILL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let seat = dec.seat;
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let s = usize::from(seat);
        let bf_z = pack_dest(zone::battlefield(4), Pos::Bottom);
        let zones = [(zone::hand(s), hand), (zone::graveyard(s), gy)];
        for (k, &card) in bf.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300 + k as u32, bf_z, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(seat);
            sl.set_owner(if card == SAC_THEIRS { (seat + 1) % 4 } else { seat });
            sl.status &= !(status::SICK | status::TAPPED | status::TOKEN);
            if card == SAC_TOKEN {
                sl.status |= status::TOKEN;
            }
        }
        for (j, (z, cards)) in zones.into_iter().enumerate() {
            for (k, &card) in cards.iter().enumerate() {
                let (b, to) = (cx.batch().unwrap(), pack_dest(z, Pos::Top));
                let id = 400 + 100 * j as u32 + k as u32;
                let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
                cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize].set_owner(seat);
            }
        }
    }
    let hit = {
        let armed = gx_alloc::check::arm();
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
        let count = legal::fill(&mut cx, f, k);
        let hit =
            (0..count).any(|i| class_of(legal::nth(&mut cx, f, k, i).unwrap()) == class::CAST);
        assert_eq!(armed.disarm(), 0);
        hit
    };
    if until == Until::Listed || !hit {
        return (hit, None, None);
    }
    // The board was set after the decision was posed: pose it again (as `sba7`).
    g.control.flags &= !gx_state::event::emit::DECISION_PENDING;
    let o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let Outcome::Decision(mut dec) = o else { panic!("{o:?}") };
    let (mut cast, mut offered) = (false, false);
    for _ in 0..40 {
        let codes: Vec<u32> = {
            let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
            let count = legal::fill(&mut cx, f, k);
            (0..count).map(|i| legal::nth(&mut cx, f, k, i).unwrap()).collect()
        };
        if let Until::Window(n) = until
            && cast
            && codes.iter().any(|&c| class_of(c) == class::MANA)
        {
            let yard = zone::graveyard(usize::from(seat));
            let gone = g.slots.iter().enumerate().filter(|(_, s)| s.zone == yard).take(n);
            let gone: Vec<u32> =
                gone.map(|(i, s)| u32::from(s.incarnation) << 16 | i as u32).collect();
            let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            for id in gone {
                let (b, to) = (cx.batch().unwrap(), pack_dest(zone::exile(4), Pos::Top));
                cx.emit_with(&Event::zone_move(b, id, to, Cause::Exile), &[]).unwrap();
            }
            let f = cx.frame(dec.frame).unwrap();
            let Ok(asked) = question::window(&mut cx, f, Yield::default()) else {
                panic!("the payment is no question")
            };
            let mut plan = Plan::NONE;
            return (hit, None, Some(judge(&asked.question(), &mut plan)));
        }
        if cast && dec.kind == DecisionKind::Priority {
            let zones = |card: u16| -> Vec<u8> {
                g.slots.iter().filter(|s| s.card == card).map(|s| s.zone).collect()
            };
            return (hit, Some((offered, [zones(ESC), zones(BODY), zones(SAC)])), None);
        }
        let sac = g.slots.iter().enumerate().find_map(|(i, s)| {
            (s.card == SAC && s.zone == zone::battlefield(4))
                .then(|| code(class::MANA, operand(i as u16, 0)))
        });
        let at = |want: &dyn Fn(u32) -> bool| codes.iter().position(|&c| want(c));
        let i = if dec.kind == DecisionKind::Priority {
            cast = true;
            at(&|c| class_of(c) == class::CAST)
        } else if let Some(i) = sac.and_then(|m| at(&|c| c == m)) {
            offered = true;
            Some(i)
        } else {
            at(&|c| class_of(c) == class::MANA)
                .or_else(|| at(&|c| class_of(c) == class::CHOOSE))
                .or_else(|| at(&|c| c == code(class::DONE, 0)))
        };
        let i = i.unwrap_or_else(|| panic!("{dec:?}: {codes:x?}"));
        let o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, i as u16);
        let Outcome::Decision(next) = o.unwrap() else { panic!("no decision") };
        dec = next;
    }
    panic!("the cast did not finish")
}

/// CR 601.2g-h, 702.138a: the creature's own sacrifice puts its card into the
/// graveyard before the escape cost is paid, so the escape may exile it and
/// leave a card for the other source's exile. A token is no card.
#[test]
fn a_card_a_mana_sacrifice_puts_in_the_graveyard_pays_an_escape_exile() {
    assert!(listed(&[SAC, URN], &[], &[ESC, BODY, BODY]));
    assert!(listed(&[URN, SAC], &[], &[ESC, BODY, BODY]));
    assert!(!listed(&[SAC_TOKEN, URN], &[], &[ESC, BODY, BODY]));
    assert!(!listed(&[SAC, URN], &[], &[ESC, BODY]));
}

/// CR 601.2g-h, 702.138a: one other graveyard card is short of the escape's
/// two now, but the creature's own sacrifice for mana puts the second there
/// before the costs are paid, so the cast is listed, the window offers that
/// sacrifice, and the escape exiles both cards. A token is no card, and with
/// nothing to come the count stays short (#6546).
#[test]
fn an_escape_short_of_cards_now_counts_the_card_a_mana_sacrifice_brings() {
    assert!(listed(&[SAC, PEAK], &[], &[ESC, BODY]));
    assert!(listed(&[PEAK, SAC], &[], &[ESC, BODY]));
    assert!(listed(&[SAC, SAC], &[], &[ESC]));
    assert!(!listed(&[SAC_TOKEN, PEAK], &[], &[ESC, BODY]));
    assert!(!listed(&[PEAK, PEAK], &[], &[ESC, BODY]));
    assert!(!listed(&[SAC, PEAK], &[], &[ESC]));
    let (hit, paid, _) = run(&[SAC, PEAK], &[], &[ESC, BODY], Until::Cast);
    let (offered, [esc, body, sac]) = paid.expect("listed and played");
    assert!(hit && offered, "the window offers the sacrifice");
    assert_eq!(esc.last(), Some(&zone::stack(4)), "{esc:?}");
    assert_eq!(body.last(), Some(&zone::exile(4)), "{body:?}");
    assert!(sac.contains(&zone::exile(4)), "{sac:?}");
}

/// CR 118.3, 601.2h, 605.3a: with every other card held for the escape cost,
/// the graveyard source makes no mana, so the other source may tap it.
#[test]
fn a_graveyard_source_with_no_card_left_may_be_tapped_for_a_cost() {
    assert!(listed(&[HELPER, URN, PEAK], &[], &[ESC, BODY, BODY]));
    assert!(listed(&[URN, PEAK, HELPER], &[], &[ESC, BODY, BODY]));
    assert!(!listed(&[HELPER, PEAK], &[], &[ESC, BODY, BODY]));
    assert!(!listed(&[URN, PEAK], &[], &[ESC, BODY, BODY]));
}

/// CR 701.61a, 118.3, 702.66a: forage exiles three graveyard cards or
/// sacrifices a Food; beside another source's exile, each card pays one of
/// them once, and beside delve the forage may be left unpaid.
#[test]
fn forage_mana_shares_the_graveyard_with_other_exiles() {
    let four = [BODY; 4];
    assert!(listed(&[FORAGER, URN], &[TRIPLE], &four));
    assert!(listed(&[URN, FORAGER], &[TRIPLE], &four));
    assert!(!listed(&[FORAGER, URN], &[TRIPLE], &four[..3]));
    assert!(listed(&[FORAGER, PEAK], &[TRIPLE], &four[..3]));
    assert!(!listed(&[FORAGER, PEAK], &[TRIPLE], &four[..2]));
    assert!(listed(&[FORAGER, FOOD, PEAK], &[TRIPLE], &[]));
    assert!(listed(&[FORAGER, PEAK], &[DELVER], &four));
    assert!(!listed(&[FORAGER, PEAK], &[DELVER], &four[..3]));
}

/// CR 702.66a, 601.2h, 404.2, 614.1a: `{4}{R}` with three cards in the graveyard. The creature that
/// makes the {R} is the fourth card where its sacrifice puts it into the caster's graveyard: the
/// judge says yes. It is not where another player owns it, a certain no, nor where a replacement or
/// its own cost exiles it: never yes, though something else could still put such a card there.
#[test]
fn delve_counts_a_card_given_up_for_mana_only_where_it_goes_to_the_graveyard() {
    let ask = |bf: &[u16]| run(bf, &[DELVER], &[BODY; 4], Until::Window(1)).2.expect("a window");
    assert_eq!(ask(&[SAC]), Answer::Yes);
    assert_eq!(ask(&[SAC_THEIRS]), Answer::No);
    assert_ne!(ask(&[EXILED]), Answer::Yes);
    // What exiles every card is there for the whole payment, or it can be given up first.
    assert_eq!(ask(&[SAC, stub::DIE_TO_EXILE]), Answer::No);
    let bf = [SAC, OUTLET, stub::DIE_TO_EXILE];
    let last = run(&bf, &[DELVER], &[BODY; 4], Until::Window(2)).2.expect("a window");
    assert_ne!(last, Answer::No);
}

/// CR 702.66a, 601.2g, 601.2h: `{4}{R}` with an empty graveyard. Three creatures give {R} each and
/// are three cards to exile after that, enough; one of them beside two lands gives four in all.
#[test]
fn delve_counts_the_cards_given_up_for_mana_when_the_graveyard_is_empty() {
    let ask = |bf: &[u16]| run(bf, &[DELVER], &[BODY; 2], Until::Window(2)).2.expect("a window");
    assert_eq!((ask(&[SAC; 3]), ask(&[SAC, PEAK, PEAK])), (Answer::Yes, Answer::No));
}

/// CR 602.5b: abilities that share a limit of once each turn give their mana once, whatever stands
/// between them and also when one of them costs mana. `{4}{R}` with delve needs four cards beside
/// them; with three it is one short.
#[test]
fn abilities_with_one_limit_are_used_once() {
    for card in [ONCE, ONCE_COSTS] {
        let ask = |gone| run(&[card], &[DELVER], &[BODY; 5], Until::Window(gone)).2.unwrap();
        assert_eq!(ask(1), Answer::Yes, "{card}");
        // What could not be told apart is left out with its mark: no certain answer then.
        assert_ne!(ask(2), Answer::Yes, "{card}");
    }
    let ask = |gone| run(&[ONCE], &[DELVER], &[BODY; 5], Until::Window(gone)).2.unwrap();
    assert_eq!(ask(2), Answer::No);
}

/// CR 601.2h, 702.66a: `{R}` with one land, and {1} more for the creature it targets. A spell with
/// delve whose own cost sacrifices that creature can pay it first and exile the card for the {1}, so
/// the listing keeps it. Without delve, or without the sacrifice, nothing pays the {1}.
#[test]
fn a_delve_spell_that_gives_up_a_card_itself_is_listed() {
    let with_one_land = [RITE, DRY, FREE].map(|s| listed(&[TAXER, PEAK], &[s], &[]));
    assert_eq!(with_one_land, [true, false, false]);
    assert!([DRY, FREE].iter().all(|&s| listed(&[TAXER, PEAK, PEAK], &[s], &[])));
}
