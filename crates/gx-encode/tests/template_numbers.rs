//! What a card template says of an event, an effect, a cost part and a payment: every event and effect
//! has a number of its own, a cost part says what it takes (CR 118.3) and a payment an instruction
//! makes what it costs (CR 118.12).

gx_alloc::install!();

use gx_core::exec::entry_key;
use gx_encode::facts::{CardFacts, card_key};
use gx_encode::templates::{CardTemplates, TemplateKind, hash_feature, tag};
use gx_prog::casting::Casting;
use gx_prog::filter::{Clause, Filter};
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::part;
use gx_prog::spell::{Ability, Leg, On, Spell, Trigger, leg};
use gx_prog::subtype_kinds::ty;
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer, zone_bit};

const FIELD: u8 = zone_bit::BATTLEFIELD;
const YARD: u8 = zone_bit::GRAVEYARD;

/// Every event, by its number less 1.
#[rustfmt::skip]
const EVENTS: [On; 81] = [
    On::Enter, On::Die, On::Leave, On::ToExile(FIELD), On::LeaveToHand, On::ToGraveyard,
    On::Step(0), On::Attacks, On::Blocks, On::Tapped, On::Cast, On::Draw, On::GainLife,
    On::LoseLife, On::Damage, On::Discard, On::Transforms, On::TurnedFaceUp, On::ManifestDread,
    On::RingTempts, On::Unattached, On::ClassLevel, On::Unblocked, On::BlockersDeclared,
    On::Chapter, On::Countered, On::PlayerLoses, On::PhasesOut, On::DamagePrevented,
    On::Sacrifice, On::State, On::BecomesTarget, On::LeaveGraveyard, On::CommitsCrime,
    On::Room, On::CopiesSpell, On::Unlock, On::FullyUnlock, On::GetsEnergy,
    On::DayNightChanges, On::ControlChange, On::BecomesMonstrous, On::Connives,
    On::CreatesToken, On::ExertAttack, On::Exerts, On::Fights, On::Crewed,
    On::LeaveToCommand, On::ToHand(FIELD), On::ToLibrary(FIELD), On::Expend(4), On::Dilemma,
    On::PhasesIn, On::Scries, On::Surveils, On::Explores, On::Amasses, On::Exploits,
    On::PlaysLand, On::Untapped, On::Counter(1), On::LeaveAlive, On::Plotted,
    On::EntersAttacking, On::OpeningHand(0), On::Mills, On::PlayerBecomesTarget,
    On::Activated(0), On::Proliferates, On::CompletesDungeon, On::Shuffles, On::WinsFlip,
    On::Attached, On::ObjectActs(0), On::Designated(0), On::PlaysLandFrom(YARD), On::Acts(23),
    On::RollsDie, On::Mutates, On::ToExile(YARD),
];

/// Every continuous effect, by its number less 1.
#[rustfmt::skip]
const EFFECTS: [CeOp; 31] = [
    CeOp::Control, CeOp::AddTypes, CeOp::SetTypes, CeOp::RemoveTypes, CeOp::AddSubtypes,
    CeOp::RemoveSubtypes, CeOp::SetSubtypes, CeOp::AddColors, CeOp::SetColors,
    CeOp::AddKeywords, CeOp::RemoveKeywords, CeOp::RemoveAll, CeOp::SetPt, CeOp::ModPt,
    CeOp::Switch, CeOp::Rule, CeOp::Copy, CeOp::SetCreatureSubtypes, CeOp::ClearLandSubtypes,
    CeOp::SetPower, CeOp::SetToughness, CeOp::ModPtCount, CeOp::SetPtCount, CeOp::AddChosenType,
    CeOp::Double, CeOp::GrantTrigger, CeOp::GrantActivated, CeOp::GrantStatic,
    CeOp::GrantActivatedOf, CeOp::SetName, CeOp::GrantKeywordsOf,
];

const PAY: [Op; 1] = [Op {
    opcode: Opcode::PayCost as u8,
    modes: 0,
    a: 0,
    b: 0,
    c: 0,
}];
/// The signature bits the two filters ask for, and the subtype id of the second.
const LAND_BIT: u128 = 1 << 5;
const DESERT: u16 = 9;

const fn takes(kind: u8, n: u16, filter: Filter) -> [Leg; 1] {
    [Leg { kind, n, filter }]
}

const fn land() -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: LAND_BIT,
        want: LAND_BIT,
        patch: 0,
    };
    f.n = 1;
    f
}

const fn desert() -> Filter {
    let mut f = Filter::ANY;
    f.subs[0] = DESERT;
    f.subs_n = 1;
    f
}

static LEGS: [[Leg; 1]; 3] = [
    takes(leg::SACRIFICE, 1, Filter::ANY),
    takes(leg::SACRIFICE, 1, land()),
    takes(leg::SACRIFICE, 1, desert()),
];
static ENERGY: [[Leg; 1]; 3] = [
    takes(part::PAY_ENERGY, 2, Filter::ANY),
    takes(part::PAY_ENERGY, 3, Filter::ANY),
    takes(leg::LIFE, 3, Filter::ANY),
];
static CASTS: [Casting; 2] = [
    Casting {
        alt: LEGS[1][0],
        ..Casting::NONE
    },
    Casting {
        alt: LEGS[2][0],
        ..Casting::NONE
    },
];
static STATICS: [Static; 31] = {
    let mut out = [Static {
        routine: 0,
        parts: 1,
        zones: 0,
    }; 31];
    let mut i = 0;
    while i < 31 {
        out[i].routine = 500 + i as u16;
        i += 1;
    }
    out
};

/// Card 1: triggers that pay, abilities with costs, castings, statics. Cards from 10 on: one event each.
struct Book {
    desert: &'static str,
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: ty::LAND,
            ..Face::default()
        }
    }
    fn subtype_name(&self, id: u16) -> Option<&str> {
        (id == DESERT).then_some(self.desert)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let costs = match (card, i) {
            (1, 0..3) => &LEGS[usize::from(i)],
            (1, 3..6) => &ENERGY[usize::from(i) - 3],
            _ => return None,
        };
        Some(Ability {
            tap: true,
            mana: i >= 3,
            costs,
            ..Ability::default()
        })
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        let on = match (card, i) {
            (1, 0..3) => On::Enter,
            (10.., 0) => *EVENTS.get(usize::from(card - 10))?,
            _ => return None,
        };
        Some(Trigger {
            on,
            seat: 0,
            this: 0,
            filter: Filter::ANY,
            effect: Spell {
                ops: if card == 1 { &PAY } else { &[] },
                routine: 40 + u16::from(i),
                ..Spell::EMPTY
            },
        })
    }
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        let i = (0..3u16).find(|&i| key == entry_key(40 + i, i))?;
        Some(Ability {
            cost: [0, 0, 0, 0, 0, 0, 0, 1],
            costs: &ENERGY[usize::from(i)],
            ..Ability::default()
        })
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == 1 { &CASTS } else { &[] }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == 1 { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, _: u8) -> Option<Part> {
        Some(Part {
            layer: layer::L6,
            op: *EFFECTS.get(usize::from(routine.checked_sub(500)?))?,
            arg: 0,
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: CeFilter::SELF,
        })
    }
}

fn templates(desert: &'static str) -> CardTemplates {
    let book = Book { desert };
    let cards = 9 + EVENTS.len() as u16;
    CardTemplates::build(&book, cards, &CardFacts::build(&book, cards))
}

/// The leaves of template `i` of `kind` of card `card`.
fn leaves(t: &CardTemplates, card: u16, kind: TemplateKind, i: u8) -> &[(i32, i32)] {
    let all = t.get(card, 0);
    let one = all.iter().find(|x| x.kind == kind && x.index == i);
    &one.expect("a template").leaves
}

#[test]
fn every_event_and_effect_has_a_number_of_its_own() {
    let t = templates("Desert");
    for (i, on) in (0u16..).zip(EVENTS) {
        let of = leaves(&t, 10 + i, TemplateKind::TriggeredAbility, 0);
        let want = (hash_feature(tag::TRIGGER_ON, u64::from(i) + 1, 0), 1);
        assert!(of.contains(&want), "{on:?}");
    }
    for (i, op) in (0u8..).zip(EFFECTS) {
        let of = leaves(&t, 1, TemplateKind::StaticAbility, i);
        let want = (hash_feature(tag::PART_OP, u64::from(i) + 1, 0), 1);
        assert!(of.contains(&want), "{op:?}");
    }
    let arg = hash_feature(tag::TRIGGER_ARG, 52, 4);
    let expend = leaves(&t, 10 + 51, TemplateKind::TriggeredAbility, 0);
    assert!(expend.contains(&(arg, 1)), "which total");
}

#[test]
fn a_cost_part_says_what_it_takes() {
    let t = templates("Desert");
    let sac = u64::from(leg::SACRIFICE);
    let land = (
        hash_feature(tag::LEG_FILTER_BIT, sac, LAND_BIT.trailing_zeros().into()),
        1,
    );
    let sub = |name| {
        let key = card_key(name) as u64;
        (hash_feature(tag::LEG_FILTER_SUBTYPE, sac, key), 1)
    };
    let has = |t, kind, i| {
        let of = leaves(t, 1, kind, i);
        assert!(of.contains(&(hash_feature(tag::ABILITY_LEG_KIND, sac, 0), 1)));
        [of.contains(&land), of.contains(&sub("Desert"))]
    };
    let want = [[false, false], [true, false], [false, true]];
    assert_eq!([0, 1, 2].map(|i| has(&t, TemplateKind::ActivatedAbility, i)), want);
    assert_eq!([0, 1].map(|i| has(&t, TemplateKind::AltCast, i)), want[1..]);
    // The subtype is told by its name: the id is one program's own number.
    assert!(!has(&templates("Cave"), TemplateKind::ActivatedAbility, 2)[1]);
}

#[test]
fn a_payment_says_its_resource_and_amount() {
    let t = templates("Desert");
    for (i, kind, n) in [
        (0u8, part::PAY_ENERGY, 2),
        (1, part::PAY_ENERGY, 3),
        (2, leg::LIFE, 3),
    ] {
        let j = u64::from(i & 1);
        let of = leaves(&t, 1, TemplateKind::TriggeredAbility, i);
        let key = u64::from(kind) | j << 8;
        let paid = (hash_feature(tag::PAY_LEG_KIND, key, 0), n);
        assert!(of.contains(&paid), "payment {i}");
        assert!(of.contains(&(hash_feature(tag::PAY_PIP, j, 7), 1)));
    }
}

#[test]
fn a_mana_ability_that_costs_energy_is_no_plain_one() {
    let t = templates("Desert");
    assert_eq!([3, 4, 5].map(|i| t.is_strategic_mana(1, 0, i)), [true, true, false]);
}
