//! #1456 items 1 and 2 (D-ARCH1; CR 400.7, 707.10): a copy of a stack object
//! takes the choices made casting it (the alternative cost id, the option
//! flags and the referenced seat), never the zone it was cast from nor the mana
//! spent on it; an ability that leaves the stack ceases to exist, so its facts
//! word goes with it, journalled so a rollback restores it.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Facts word and seat facts".

gx_alloc::install!();

use gx_state::event::{EmitError, Event, EventKind as K, designation as des, emit};
use gx_state::event::{open_mark, rollback};
use gx_state::facts as reg;
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// The free slot the ability is pushed into and the one a copy lands in.
const ABILITY_SLOT: usize = 5;
const COPY_SLOT: usize = 6;

/// The fields a copy keeps (CR 707.10): the alternative cost id, the option
/// flags, the referenced seat and the defending player an ability names (CR 508.5), never the
/// cast-from zone or the mana spent.
const COPY_FIELDS: u64 = reg::ALT.mask()
    | reg::OPT.mask()
    | reg::REF_SEAT.mask()
    | reg::ATTACKED_SEAT.mask()
    | reg::SPLICED.mask();

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

/// An empty four-seat game with one battlefield permanent (slot 0), seat 0's.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let ev = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(100);
    em(&mut g, &mut d, ev).unwrap();
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).unwrap().to_u32()
}

fn designate(a: u32, id: u8, value: u32) -> Event {
    Event::new(K::Designate, 1)
        .with_a(a)
        .with_c(u32::from(id) | value << 8)
}

/// A triggered ability in its free slot, on the stack, from the permanent at
/// slot 0.
fn push_ability(g: &mut St, d: &mut Dv) -> u32 {
    let src = obj(g, 0);
    em(
        g,
        d,
        Event::new(K::PushAbility, 1)
            .with_seat(0)
            .with_a(ABILITY_SLOT as u32)
            .with_b(src)
            .with_c(3),
    )
    .unwrap();
    obj(g, ABILITY_SLOT as u16)
}

/// The hand card at slot 0 as seat 0's spell on the stack.
fn cast(g: &mut St, d: &mut Dv) -> u32 {
    let a = obj(g, 0);
    em(g, d, Event::new(K::PushSpell, 1).with_a(a)).unwrap();
    obj(g, 0)
}

/// #1456 item 1 (CR 400.7): a popped ability ceases to exist, so its facts
/// word is cleared; a rolled-back pop restores it byte for byte.
#[test]
fn a_popped_ability_clears_its_facts_word() {
    let (mut g, mut d) = game();
    let ability = push_ability(&mut g, &mut d);
    em(&mut g, &mut d, designate(ability, des::GIFT, 0)).unwrap();
    assert_eq!(g.facts[ABILITY_SLOT], 1 << 8, "the ability's word before");
    let pop = Event::new(K::PopStack, 1)
        .with_a(ability)
        .with_cause(Cause::Resolve as u8);
    em(&mut g, &mut d, pop).unwrap();
    assert_eq!(g.facts[ABILITY_SLOT], 0, "the popped ability's word");
    assert_eq!(g.slots[ABILITY_SLOT].zone, zone::NONE, "the slot is free");

    // Rollback restores the whole store, the word included.
    let (mut g, mut d) = game();
    let ability = push_ability(&mut g, &mut d);
    em(&mut g, &mut d, designate(ability, des::GIFT, 0)).unwrap();
    let snap = *g;
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let pop = Event::new(K::PopStack, 1)
        .with_a(ability)
        .with_cause(Cause::Resolve as u8);
    em(&mut g, &mut d, pop).unwrap();
    assert_eq!(g.facts[ABILITY_SLOT], 0, "the popped ability's word");
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "rollback of the pop is byte-equal");
    assert_eq!(g.facts[ABILITY_SLOT], 1 << 8, "the word is back");
}

/// #1456 item 2 (CR 707.10): `COPY_MASK` is the five fields', and a
/// copy takes them from a spell holding alt, zone, opt, spent and ref-seat;
/// the cast-from zone and the mana spent stay behind.
#[test]
fn a_copy_takes_alt_opt_and_ref_seat_only() {
    assert_eq!(reg::COPY_MASK, COPY_FIELDS, "built from its five fields");
    let (mut g, mut d) = game();
    let spell = cast(&mut g, &mut d);
    for (id, v) in [
        (des::ALT_COST, 3),
        (des::CAST_FROM, 2),
        (des::SPENT, 5),
        (des::REF_SEAT, 2),
    ] {
        em(&mut g, &mut d, designate(spell, id, v)).unwrap();
    }
    em(&mut g, &mut d, designate(spell, des::GIFT, 0)).unwrap();
    let word = g.facts[0];
    assert_eq!(
        word,
        3 | 2 << 5 | 1 << 8 | 5 << 16 | 2 << 24,
        "alt, zone, opt, spent and ref-seat on the spell"
    );
    let copy = Event::new(K::CopyStack, 1)
        .with_seat(1)
        .with_a(COPY_SLOT as u32)
        .with_b(spell);
    em(&mut g, &mut d, copy).unwrap();
    assert_eq!(
        g.facts[COPY_SLOT],
        3 | 1 << 8 | 2 << 24,
        "the copy keeps alt, opt and ref-seat"
    );
    assert_eq!(g.facts[COPY_SLOT], word & COPY_FIELDS, "nothing else");
    assert_eq!(
        g.facts[COPY_SLOT] & (reg::ZONE.mask() | reg::SPENT.mask()),
        0,
        "not the cast-from zone nor the mana spent"
    );
}

/// CR 707.10, 702.138b: a copy is not cast, so it neither escaped, nor was foretold, nor was cast by a permission of its own;
/// that an alternative cost was paid it has. Every other cost it has as the spell does.
#[test]
fn a_copy_has_the_cost_paid_and_not_how_the_spell_was_cast() {
    use reg::cast_by::{ESCAPE, FORETELL, OWN_YARD, PLAIN};
    let gift = reg::GIFT.mask();
    for alt in 0..32 {
        let to = match alt {
            ESCAPE | FORETELL => PLAIN,
            OWN_YARD => 0,
            a => a,
        };
        let zone = 2 << 5;
        assert_eq!(reg::copied(alt | zone | gift), to | gift, "value {alt}");
    }
}
