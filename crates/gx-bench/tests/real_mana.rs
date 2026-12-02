//! A real land with a choice of two colours (CR 106.1, 605.1a, 605.3a,
//! 601.2g), chosen from the release by its compiled shape, never by name:
//! its types carry `gx_compile::layout::types::LAND` and its only abilities
//! are two cost-free `{T}` mana abilities adding one mana of each of two
//! distinct colours, lowered from a two-colour choice. With only one copy
//! untapped on the battlefield and an empty pool, a two-pip spell needing
//! one pip of each colour (and one needing two pips of one colour) is not
//! offered, while a one-pip spell of either colour is offered, opens the
//! mana window listing both abilities, and activating the matching ability
//! taps the land, adds and spends that one mana (leaving an empty pool) and
//! puts the spell on the stack; activating the other colour rolls back; and
//! activating either ability with priority taps the land and puts one mana
//! of that colour in the pool. Armed: zero allocations. Fails loudly if the
//! card release is absent or holds no matching land.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::{AbilityRow, Row, types};
use gx_core::control::activate::{self, potential};
use gx_core::control::cast;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, code};
use gx_core::mana::{self as core_mana, pays};
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Card ids in the test `RealBook`: 1 the real land, 2 to 5 the test spells.
const CARD_SOURCE: u16 = 1;
const CARD_TWIN: u16 = 2;
const CARD_DOUBLE_A: u16 = 3;
const CARD_ONE_A: u16 = 4;
const CARD_ONE_B: u16 = 5;

fn pool() -> Vec<Lowered> {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    lower::cached(&rel).expect("the faces decode")
}

/// Colour index (WUBRG, 0..5) of a cost-free `{T}` mana ability adding one
/// unit of one coloured mana.
fn single_colour_tap(ab: &AbilityRow) -> Option<u8> {
    if ab.mana
        && ab.tap
        && ab.cost == [0; 8]
        && ab.legs.is_empty()
        && ab.identity == 0
        && ab.zone == 0
    {
        match ab.adds.as_slice() {
            &[(c, 1)] if c < 5 => Some(c),
            _ => None,
        }
    } else {
        None
    }
}

/// The two distinct WUBRG colours of a real land whose types carry
/// `types::LAND`, whose lowered abilities include a two-colour `{T}` choice
/// (no colourless) and whose compiled row has exactly two cost-free `{T}`
/// mana abilities adding one mana of each of those two colours.
fn choice_land(l: &Lowered) -> Option<([u8; 2], Row)> {
    let mut choice = None;
    for a in &l.card.abilities {
        match a {
            Ability::Enter(_) => {}
            Ability::Activated { cost, body, .. } => {
                if cost.parts != [CostPart::Tap] || !body.targets.is_empty() {
                    return None;
                }
                let [
                    Effect::AddManaChoice {
                        colours,
                        amount: 1,
                        identity: false,
                    },
                ] = body.effects.as_slice()
                else {
                    return None;
                };
                let &[a, b] = colours.as_slice() else {
                    return None;
                };
                if a == b || a == Mana::C || b == Mana::C || choice.is_some() {
                    return None;
                }
                choice = Some([a as u8, b as u8]);
            }
            _ => return None,
        }
    }
    let want = choice?;
    let row = gx_compile::layout::compile(&l.card, &Default::default()).ok()?;
    if row.types & types::LAND == 0 || row.types & types::CREATURE != 0 {
        return None;
    }
    let [ab0, ab1] = row.abilities.as_slice() else {
        return None;
    };
    let got = [single_colour_tap(ab0)?, single_colour_tap(ab1)?];
    (got[0] != got[1] && got == want).then_some((got, row))
}

fn instant_costing(pips: [u8; 6]) -> Lowered {
    Lowered {
        oracle_id: "stub".into(),
        name: "stub".into(),
        kinds: Default::default(),
        card: Card {
            types: vec![CardType::Instant],
            supertypes: vec![],
            subtypes: vec![],
            cost: Some(ManaCost {
                pips,
                ..ManaCost::default()
            }),
            pt: None,
            abilities: vec![Ability::Spell(Body {
                targets: vec![],
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
            })],
        },
        ..Default::default()
    }
}

struct Slots {
    source: [u16; 4],
    twin: [u16; 4],
    double_a: [u16; 4],
    one_a: [u16; 4],
    one_b: [u16; 4],
}

struct Play {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    slots: Slots,
}

impl Play {
    fn new(land: &Lowered, colours: [u8; 2]) -> Self {
        let mut twin_pips = [0u8; 6];
        twin_pips[usize::from(colours[0])] = 1;
        twin_pips[usize::from(colours[1])] = 1;
        let mut double_a_pips = [0u8; 6];
        double_a_pips[usize::from(colours[0])] = 2;
        let mut one_a_pips = [0u8; 6];
        one_a_pips[usize::from(colours[0])] = 1;
        let mut one_b_pips = [0u8; 6];
        one_b_pips[usize::from(colours[1])] = 1;

        let twin = instant_costing(twin_pips);
        let double_a = instant_costing(double_a_pips);
        let one_a = instant_costing(one_a_pips);
        let one_b = instant_costing(one_b_pips);
        let book = RealBook::of(&[land, &twin, &double_a, &one_a, &one_b])
            .expect("the land and test spells compile into the program");
        assert!(book.has_flex_mana(), "a two-colour land has flexible mana");

        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        g.set_rng(&Xoshiro256::from_seed(5));
        let deck = [CARD_SOURCE; 40];
        let decks: [&[u16]; 4] = [&deck; 4];
        let mut slots = Slots {
            source: [0; 4],
            twin: [0; 4],
            double_a: [0; 4],
            one_a: [0; 4],
            one_b: [0; 4],
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(&mut cx, &setup, game::Options::DEFAULT).unwrap();
            let mut next_id = 300u32;
            let mut create = |seat: u32, zone_id: u8, card: u16| -> u16 {
                let id = next_id;
                next_id += 1;
                let b = cx.batch().unwrap();
                let to = pack_dest(zone_id, Pos::Bottom);
                let ev =
                    Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card) | seat << 24);
                let o = cx.emit_with(&ev, &[]).unwrap();
                cx.g.slots[usize::from(o.slot)].set_controller(seat as u8);
                o.slot
            };
            for seat in 0..4u32 {
                let s = seat as usize;
                slots.source[s] = create(seat, zone::battlefield(4), CARD_SOURCE);
                slots.twin[s] = create(seat, zone::hand(s), CARD_TWIN);
                slots.double_a[s] = create(seat, zone::hand(s), CARD_DOUBLE_A);
                slots.one_a[s] = create(seat, zone::hand(s), CARD_ONE_A);
                slots.one_b[s] = create(seat, zone::hand(s), CARD_ONE_B);
            }
        }
        Self {
            g,
            d,
            x,
            book,
            slots,
        }
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap()
    }

    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }

    fn first_priority(&mut self) -> Decision {
        let mut d = decision(self.step());
        while d.kind != DecisionKind::Priority {
            d = decision(self.apply(&d, 0));
        }
        d
    }

    fn tapped(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & status::TAPPED != 0
    }

    fn zone_of(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].zone
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn pool_by_type(&mut self, seat: u8) -> [u32; mana::TYPES] {
        let mut totals = [0u32; mana::TYPES];
        for c in core_mana::pool(&mut *self.g, seat) {
            let n = u32::from(mana::count(c));
            let t = usize::from(mana::ty(mana::key_of(c)));
            if n > 0 && t < mana::TYPES {
                totals[t] += n;
            }
        }
        totals
    }

    fn potential_check(&mut self, seat: u8, colours: [u8; 2]) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let s = potential(&mut cx, seat);
        let approx = cx.env.mana_approx;
        let mut both = [0u8; 8];
        both[usize::from(colours[0])] = 1;
        both[usize::from(colours[1])] = 1;
        let mut two_a = [0u8; 8];
        two_a[usize::from(colours[0])] = 2;
        let mut one_a = [0u8; 8];
        one_a[usize::from(colours[0])] = 1;
        let mut one_b = [0u8; 8];
        one_b[usize::from(colours[1])] = 1;
        assert_eq!(s.flex.len, 1, "one untapped source is one flexible unit");
        assert_eq!(mana::ty(s.flex.keys[0]), mana::NO_TYPE);
        assert!(pays(&s, &one_a, 0), "one pip of first colour");
        assert!(pays(&s, &one_b, 0), "one pip of second colour");
        assert!(!pays(&s, &both, 0), "one source never pays one pip of each");
        assert!(
            !pays(&s, &two_a, 0),
            "one source never pays two pips of one"
        );
        assert_eq!(approx, 0, "no mana approximation");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

fn cast_code(slot: u16) -> u32 {
    code(class::CAST, cast::operand(slot, 0, 0))
}

fn mana_code(slot: u16, ability: u8) -> u32 {
    code(class::MANA, activate::operand(slot, ability))
}

/// Casts the one-pip spell for `which` (0 or 1), activating the matching
/// ability in the mana window (CR 601.2g, 605.3a), and verifies the two-pip
/// spells are not offered, the land taps, the pool empties after payment,
/// and the spell reaches the stack.
fn verify_cast_via_mana_window(land: &Lowered, colours: [u8; 2], which: u8) {
    let mut p = Play::new(land, colours);
    let armed = gx_alloc::check::arm();
    let d = p.first_priority();
    let seat = d.seat;
    let s = usize::from(seat);
    let source = p.slots.source[s];
    let twin = p.slots.twin[s];
    let double_a = p.slots.double_a[s];
    let one = if which == 0 {
        p.slots.one_a[s]
    } else {
        p.slots.one_b[s]
    };
    let other_one = if which == 0 {
        p.slots.one_b[s]
    } else {
        p.slots.one_a[s]
    };

    assert!(!p.tapped(source), "the land starts untapped");
    assert_eq!(p.pool_by_type(seat), [0; mana::TYPES], "pool starts empty");
    p.potential_check(seat, colours);

    assert!(
        p.index(&d, cast_code(twin)).is_none(),
        "CR 106.1: one source never pays a two-pip spell needing both colours"
    );
    assert!(
        p.index(&d, cast_code(double_a)).is_none(),
        "CR 106.1: one source never pays two pips of one colour"
    );
    let cast_at = p
        .index(&d, cast_code(one))
        .expect("a one-pip spell of either colour is offered");
    assert!(
        p.index(&d, cast_code(other_one)).is_some(),
        "the other colour's one-pip spell is also offered"
    );

    let win = decision(p.apply(&d, cast_at));
    assert_eq!(win.kind, DecisionKind::Choose);
    assert_eq!(
        win.topic,
        Topic::Mana,
        "CR 601.2g: casting with an empty pool opens the mana window"
    );
    let idx0 = p
        .index(&win, mana_code(source, 0))
        .expect("first colour mana ability listed in the mana window");
    let idx1 = p
        .index(&win, mana_code(source, 1))
        .expect("second colour mana ability listed in the mana window");
    assert!(
        p.index(&win, code(class::DONE, 0)).is_none(),
        "DONE is not offered while the pool cannot pay"
    );

    let pick = if which == 0 { idx0 } else { idx1 };
    let after = decision(p.apply(&win, pick));
    let allocs = armed.disarm();
    assert_eq!(allocs, 0, "the engine allocated while armed");
    assert_eq!(after.kind, DecisionKind::Priority);
    assert!(p.tapped(source), "the land tapped in the mana window");
    assert_eq!(
        p.pool_by_type(seat),
        [0; mana::TYPES],
        "the one mana added was spent to pay the spell"
    );
    assert_eq!(p.stack_len(), 1, "the one-pip spell is on the stack");
    assert_eq!(p.zone_of(one), zone::stack(4));
    assert!(
        p.index(&after, cast_code(other_one)).is_none(),
        "with the land tapped and pool empty, no second spell is offered"
    );
}

/// Activating the non-matching colour in the mana window cannot pay the
/// one-pip cost and rolls back the cast (CR 601.2h, 734.1).
fn verify_wrong_colour_rolls_back(land: &Lowered, colours: [u8; 2]) {
    let mut p = Play::new(land, colours);
    let armed = gx_alloc::check::arm();
    let d = p.first_priority();
    let seat = d.seat;
    let s = usize::from(seat);
    let source = p.slots.source[s];
    let one_a = p.slots.one_a[s];

    let cast_at = p
        .index(&d, cast_code(one_a))
        .expect("one-pip spell of colour 0 is offered");
    let win = decision(p.apply(&d, cast_at));
    assert_eq!(win.kind, DecisionKind::Choose);
    assert_eq!(win.topic, Topic::Mana);
    let wrong = p
        .index(&win, mana_code(source, 1))
        .expect("second colour mana ability listed in the mana window");
    let after = decision(p.apply(&win, wrong));
    let allocs = armed.disarm();
    assert_eq!(allocs, 0, "the engine allocated while armed");
    assert_eq!(after.kind, DecisionKind::Priority);
    assert!(!p.tapped(source), "rollback untaps the land");
    assert_eq!(
        p.pool_by_type(seat),
        [0; mana::TYPES],
        "rollback empties pool"
    );
    assert_eq!(p.stack_len(), 0, "rollback leaves the stack empty");
    assert_eq!(p.zone_of(one_a), zone::hand(s), "spell returns to hand");
}

/// Activating ability `which` with priority (CR 605.3a, 605.3b) does not use
/// the stack, taps the land, and puts exactly one mana of that colour in the
/// pool.
fn verify_priority_mana_activation(land: &Lowered, colours: [u8; 2], which: u8) {
    let mut p = Play::new(land, colours);
    let armed = gx_alloc::check::arm();
    let d = p.first_priority();
    let seat = d.seat;
    let s = usize::from(seat);
    let source = p.slots.source[s];
    let one_a = p.slots.one_a[s];
    let one_b = p.slots.one_b[s];

    let act = p
        .index(&d, mana_code(source, which))
        .expect("CR 605.3a: mana ability offered with priority");
    let after = decision(p.apply(&d, act));
    let allocs = armed.disarm();
    assert_eq!(allocs, 0, "the engine allocated while armed");
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(p.stack_len(), 0, "CR 605.3b: mana ability skips the stack");
    assert!(p.tapped(source), "activating taps the land");
    let mut expected = [0u32; mana::TYPES];
    expected[usize::from(colours[usize::from(which)])] = 1;
    assert_eq!(
        p.pool_by_type(seat),
        expected,
        "CR 106.1: pool holds exactly one mana of the chosen colour"
    );
    let (matching, other) = if which == 0 {
        (one_a, one_b)
    } else {
        (one_b, one_a)
    };
    assert!(
        p.index(&after, cast_code(matching)).is_some(),
        "matching one-pip spell is castable from the pool"
    );
    assert!(
        p.index(&after, cast_code(other)).is_none(),
        "other colour's one-pip spell is not castable from that mana"
    );
}

#[test]
fn a_real_choice_land_pays_either_colour() {
    let pool = pool();
    let (land, colours, row) = pool
        .iter()
        .find_map(|l| choice_land(l).map(|(c, r)| (l, c, r)))
        .expect("the pinned release contains a two-colour choice land");
    assert_ne!(
        row.types & types::LAND,
        0,
        "the chosen card carries types::LAND"
    );
    assert_eq!(row.abilities.len(), 2, "one ability per colour");

    verify_cast_via_mana_window(land, colours, 0);
    verify_cast_via_mana_window(land, colours, 1);
    verify_wrong_colour_rolls_back(land, colours);
    verify_priority_mana_activation(land, colours, 0);
    verify_priority_mana_activation(land, colours, 1);
    println!(
        "real_mana: colours={colours:?} abilities={}",
        row.abilities.len()
    );
}

#[test]
fn choice_land_requires_land_and_two_colours() {
    let tap_choice = |colours: Vec<Mana>| Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: vec![],
            effects: vec![Effect::AddManaChoice {
                colours,
                amount: 1,
                identity: false,
            }],
        },
    };
    let make = |types: Vec<CardType>, abilities: Vec<Ability>| Lowered {
        oracle_id: "stub".into(),
        name: "stub".into(),
        kinds: Default::default(),
        card: Card {
            types,
            supertypes: vec![],
            subtypes: vec![],
            cost: None,
            pt: None,
            abilities,
        },
        ..Default::default()
    };
    let non_land = make(
        vec![CardType::Artifact],
        vec![tap_choice(vec![Mana::U, Mana::B])],
    );
    assert!(choice_land(&non_land).is_none(), "non-land must be refused");
    let three_colours = make(
        vec![CardType::Land],
        vec![tap_choice(vec![Mana::W, Mana::U, Mana::B])],
    );
    assert!(
        choice_land(&three_colours).is_none(),
        "three-colour land must be refused"
    );
    let with_colourless = make(
        vec![CardType::Land],
        vec![tap_choice(vec![Mana::R, Mana::C])],
    );
    assert!(
        choice_land(&with_colourless).is_none(),
        "colourless choice must be refused"
    );
    let extra_ability = make(
        vec![CardType::Land],
        vec![
            tap_choice(vec![Mana::R, Mana::G]),
            Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: vec![],
                    effects: vec![Effect::AddMana(vec![(Mana::C, 1)])],
                },
            },
        ],
    );
    assert!(
        choice_land(&extra_ability).is_none(),
        "land with extra mana ability must be refused"
    );
    let two_colour_land = make(
        vec![CardType::Land],
        vec![tap_choice(vec![Mana::R, Mana::G])],
    );
    let (colours, row) = choice_land(&two_colour_land).expect("two-colour land matches");
    assert_eq!(colours, [Mana::R as u8, Mana::G as u8]);
    assert_ne!(row.types & types::LAND, 0);
}
