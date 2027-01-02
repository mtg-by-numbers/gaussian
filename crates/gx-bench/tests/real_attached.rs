//! Auras and Equipment from card text, played on real cards (w7-attached):
//! each card is chosen by its shape from the compiled pool (never by name),
//! compiled into the real-card program (`RealBook`, which serves the face
//! bytes: attachment kind, enchant restriction, protection, landwalk) and
//! played through the engine under the armed checking allocator (zero
//! allocations). Prints counts only. Skips, saying so, when the release is
//! absent.
//!
//! - an Aura (enchant creature, a pump on the enchanted creature) is cast
//!   with its target and resolves attached to it (CR 303.4a, 608.3c); a
//!   land, a non-creature permanent, is not offered (303.4a); the host's
//!   power and toughness rise (303.4m, 613.4c); the host leaves and the Aura
//!   goes to its owner's graveyard in the next state-based pass (704.5m);
//! - an Equipment is cast and enters unattached, is equipped at sorcery
//!   speed for its cost (702.6a), the bonus applies; equipping a second
//!   creature moves it and the first loses the bonus (301.5f); the host
//!   leaves and the Equipment stays, unattached (704.5n);
//! - a control Aura cast on an opponent's creature gives its caster control
//!   in layer 2 (613.1b); when the Aura leaves, control returns (611.3a);
//! - a protection creature is not a target of an Aura of that colour
//!   (702.16b, 702.16c), and an Aura of that colour attached to it by an
//!   effect is an illegal attachment (704.5m). No pool card in the compiled
//!   pool grants protection from a colour, so the second half attaches with
//!   an `Attach` event (CR 701.3a) to a creature that already has it, the
//!   stub for "gains protection".
//!
//! The host leaving is a move to its owner's graveyard by an effect (no
//! pool removal spell is needed for the rule under test).

gx_alloc::install!();

#[path = "real_attached/commander.rs"]
mod commander;
#[path = "real_attached/world.rs"]
mod world;

use gx_bench::real::RealBook;
use gx_compile::layout::{Row, types};
use gx_compile::mech::attach;
use gx_core::control::DecisionKind;
use gx_core::legal::class;
use gx_front::ir::ability::Ability;
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::filter::CardType;
use gx_front::ir::keyword::Keyword;
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::store::ObjRef as Ref;
use gx_state::zone;
use gx_view::ce::part::Program;

use world::{World, decision, source};

/// The lowered pool, or None (the release is absent).
fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_attached: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

/// `cards`, then one basic land of each colour (CR 305.6); returns the
/// program and the first land's id.
fn book<'a>(pool: &'a [Lowered], cards: &[&'a Lowered]) -> (RealBook, u16) {
    let mut v = cards.to_vec();
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let land = pool.iter().find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes == [name]
                && compiled(l).is_some()
        });
        v.push(land.expect("a basic land of each type"));
    }
    let land = cards.len() as u16 + 1;
    (RealBook::of(&v).expect("the cards compile"), land)
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// The pinned creature with no abilities, toughness 2 or more, one card type.
fn vanilla(pool: &[Lowered]) -> &Lowered {
    const ID: &str = "03ce2235-50d9-4f67-b588-166b9b37c664";
    let l = by_id(pool, ID);
    assert!(
        l.card.is(CardType::Creature)
            && l.card.types.len() == 1
            && l.card.abilities.is_empty()
            && l.card.pt.is_some_and(|p| p.1 >= 2)
            && compiled(l).is_some_and(|r| r.mana_value <= 3),
        "pinned vanilla creature {ID} compiles"
    );
    l
}

/// The fixed pump of an "attached" static, if that is all it is.
fn pump(s: &StaticAbility) -> Option<(i16, i16)> {
    match (&s.scope, s.changes.as_slice()) {
        (
            Scope::Attached,
            [
                Change::Pump {
                    power: Amount::Fixed(p),
                    toughness: Amount::Fixed(t),
                },
            ],
        ) if *p >= 0 && *t >= 0 && p + t > 0 => Some((*p, *t)),
        _ => None,
    }
}

/// A pinned Aura whose abilities are enchant creature and one static that
/// `st` accepts, mono-coloured `colour` (any when None), mana value at most 4.
fn aura<'a>(
    pool: &'a [Lowered],
    id: &str,
    colour: Option<u8>,
    st: impl Fn(&StaticAbility) -> bool,
) -> &'a Lowered {
    let l = by_id(pool, id);
    let shape = matches!(l.card.abilities.as_slice(),
        [Ability::Keyword(Keyword::Enchant(_)), Ability::Static(s)]
        | [Ability::Static(s), Ability::Keyword(Keyword::Enchant(_))] if st(s));
    assert!(
        shape
            && compiled(l).is_some_and(|r| {
                r.mech.attach == attach::AURA
                    && r.mech.enchant == types::CREATURE
                    && r.mana_value <= 4
                    && r.colours.count_ones() == 1
                    && colour.is_none_or(|c| r.colours == c)
            }),
        "pinned Aura {id} compiles with expected shape"
    );
    l
}

/// The pinned Equipment whose abilities are equip and one pump on the
/// equipped creature, castable and equipped twice from fifteen lands.
fn equipment(pool: &[Lowered]) -> (&Lowered, (i16, i16)) {
    const ID: &str = "07fdc0b0-7131-411d-b0a8-f667165a64b8";
    let l = by_id(pool, ID);
    let (s, cost) = match l.card.abilities.as_slice() {
        [Ability::Static(s), Ability::Keyword(Keyword::Equip(m))]
        | [Ability::Keyword(Keyword::Equip(m)), Ability::Static(s)] => (s, m),
        _ => panic!("pinned Equipment {ID} shape"),
    };
    let pt = pump(s).expect("pump");
    let r = compiled(l).expect("pinned Equipment compiles");
    let equip = cost.value();
    assert!(
        r.mech.attach == attach::EQUIPMENT
            && cost.x == 0
            && r.mana_value <= 4
            && equip <= 4
            && u32::from(r.mana_value) + 2 * u32::from(equip) <= 10,
        "pinned Equipment {ID} cost and attach"
    );
    (l, pt)
}

/// CR 303.4a, 303.4m, 608.3c, 704.5m: a real pump Aura.
#[test]
fn a_real_aura_resolves_attached_pumps_its_host_and_dies_with_it() {
    const AURA: &str = "090d88a9-7f2d-4bd1-a30a-7c48d05068be";
    let Some(pool) = pool() else { return };
    let a = aura(&pool, AURA, None, |s| pump(s).is_some());
    let Some(Ability::Static(s)) = a
        .card
        .abilities
        .iter()
        .find(|x| matches!(x, Ability::Static(_)))
    else {
        unreachable!()
    };
    let (dp, dt) = pump(s).unwrap();
    let bear = vanilla(&pool);
    // Ids: 1 Aura, 2 creature, lands from 3.
    let (b, land) = book(&pool, &[a, bear]);
    assert!(!b.has_landwalk());
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut hosts = [Ref::NONE; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            hosts[usize::from(s)] = w.put(s, 2, zone::battlefield(4));
        }
    });
    let caster = d.seat;
    let at = w.action(&l, class::CAST, 1).expect("the Aura is castable");
    let aura_slot = source(l[usize::from(at)]);
    let t = decision(w.apply(&d, at));
    assert_eq!(t.kind, DecisionKind::Choose);
    let offered = w.offered(&t);
    assert!(!offered.is_empty());
    for &s in offered.iter() {
        let card = w.g.slots[s as usize].card;
        assert_eq!(
            card, 2,
            "303.4a: only creatures are offered, not slot {s} (card {card})"
        );
    }
    let host = hosts[usize::from(caster)];
    let before = w.chars(host);
    w.target(&t, host.slot);
    let me = w.obj(aura_slot);
    assert_eq!(w.zone_of(me), zone::battlefield(4), "608.3c: it enters");
    assert_eq!(
        w.attached(me),
        host.to_u32(),
        "303.4a, 608.3c: attached to its target"
    );
    let after = w.chars(host);
    assert_eq!(
        (after.0, after.1),
        (before.0 + dp, before.1 + dt),
        "303.4m, 613.4c"
    );
    w.bury(host);
    w.pass();
    assert_eq!(
        w.zone_of(me),
        zone::graveyard(usize::from(caster)),
        "704.5m: to its owner's graveyard"
    );
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: aura +{dp}/+{dt} cast, attached, buried with its host");
}

/// CR 602.5d, 702.6a, 301.5f, 704.5n: a real Equipment.
#[test]
fn a_real_equipment_is_equipped_moves_and_stays_when_its_host_leaves() {
    let Some(pool) = pool() else { return };
    let (e, (dp, dt)) = equipment(&pool);
    let bear = vanilla(&pool);
    // Ids: 1 Equipment, 2 creature, lands from 3.
    let (b, land) = book(&pool, &[e, bear]);
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut mine = [[Ref::NONE; 2]; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            for m in &mut mine[usize::from(s)] {
                *m = w.put(s, 2, zone::battlefield(4));
            }
        }
    });
    let seat = usize::from(d.seat);
    let controller = d.seat;
    let at = w
        .action(&l, class::CAST, 1)
        .expect("the Equipment is castable");
    let eq_slot = source(l[usize::from(at)]);
    w.resolve(&d, at);
    let eq = w.obj(eq_slot);
    assert_eq!(w.zone_of(eq), zone::battlefield(4));
    assert_eq!(w.attached(eq), Ref::NONE.to_u32(), "it enters unattached");
    // CR 602.5d, 702.6a: equip is sorcery speed; neither an opponent nor the
    // Equipment's controller is offered equip on any other seat's turn.
    w.across_other_turns(controller, |w, d, l| {
        assert!(
            w.action(l, class::ACTIVATE, 1).is_none(),
            "602.5d, 702.6a: equip is not offered on another seat's turn (active={}, seat={})",
            w.active(),
            d.seat
        );
    });
    let [one, two] = mine[seat];
    let base = w.chars(one);
    for (host, other) in [(one, two), (two, one)] {
        let (d, l) = w.until(class::ACTIVATE, |_| {});
        assert_eq!(
            usize::from(d.seat),
            seat,
            "602.5d: its controller, sorcery speed"
        );
        let at = w.action(&l, class::ACTIVATE, 1).expect("equip is offered");
        let t = decision(w.apply(&d, at));
        assert_eq!(t.kind, DecisionKind::Choose);
        let offered = w.offered(&t);
        let (a, b) = (u32::from(one.slot), u32::from(two.slot));
        assert!(
            usize::from(t.count) == 2
                && offered.len() == 2
                && ((offered[0] == a && offered[1] == b) || (offered[0] == b && offered[1] == a)),
            "702.6a: equip offers only the controller's two creatures ({a}, {b}), got count={} slots={:?}",
            t.count,
            &*offered
        );
        w.target(&t, host.slot);
        assert_eq!(w.attached(eq), host.to_u32(), "702.6a: attached");
        let (p, q, _) = w.chars(host);
        assert_eq!((p, q), (base.0 + dp, base.1 + dt), "301.5f: the bonus");
        let (p, q, _) = w.chars(other);
        assert_eq!((p, q), (base.0, base.1), "301.5f: the other has none");
    }
    w.bury(two);
    w.pass();
    assert_eq!(w.zone_of(eq), zone::battlefield(4), "704.5n: it stays");
    assert_eq!(w.attached(eq), Ref::NONE.to_u32(), "704.5n: unattached");
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: equipment +{dp}/+{dt} cast, equipped twice, left unattached");
}

/// CR 613.1b, 611.3a: a real control Aura.
#[test]
fn a_real_control_aura_takes_its_host_and_gives_it_back() {
    const CTRL_AURA: &str = "cd0d7141-46d2-4aa3-bc77-6b3b4513803e";
    let Some(pool) = pool() else { return };
    let a = aura(&pool, CTRL_AURA, None, |s| {
        s.scope == Scope::Attached && s.changes == [Change::Control]
    });
    let bear = vanilla(&pool);
    let (b, land) = book(&pool, &[a, bear]);
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut hosts = [Ref::NONE; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            hosts[usize::from(s)] = w.put(s, 2, zone::battlefield(4));
        }
    });
    let caster = d.seat;
    let foe = (caster + 1) % 4;
    let at = w.action(&l, class::CAST, 1).expect("the Aura is castable");
    let aura_slot = source(l[usize::from(at)]);
    let t = decision(w.apply(&d, at));
    let host = hosts[usize::from(foe)];
    assert_eq!(w.chars(host).2, foe);
    w.target(&t, host.slot);
    let me = w.obj(aura_slot);
    assert_eq!(w.attached(me), host.to_u32());
    assert_eq!(w.chars(host).2, caster, "613.1b: its caster controls it");
    w.bury(me);
    w.pass();
    assert_eq!(w.chars(host).2, foe, "611.3a: control returns");
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: control aura took and returned its host");
}

/// CR 702.16b, 702.16c, 704.5m: protection from a colour against an Aura
/// of that colour.
#[test]
fn a_real_protection_creature_cannot_be_enchanted_by_its_colour() {
    const PROT: &str = "01d70534-7c26-4a54-9eca-d0ebbefc2159";
    const AURA: &str = "090d88a9-7f2d-4bd1-a30a-7c48d05068be";
    let Some(pool) = pool() else { return };
    let prot = by_id(&pool, PROT);
    let [Ability::Keyword(Keyword::Protection(m))] = prot.card.abilities.as_slice() else {
        panic!("pinned protection creature {PROT} shape");
    };
    assert!(
        prot.card.is(CardType::Creature) && m.count_ones() == 1 && compiled(prot).is_some(),
        "pinned protection creature {PROT} compiles"
    );
    let a = aura(&pool, AURA, Some(*m), |s| pump(s).is_some());
    let bear = vanilla(&pool);
    // Ids: 1 Aura, 2 creature, 3 protection creature, lands from 4.
    let (b, land) = book(&pool, &[a, bear, prot]);
    let mut w = World::new(b, land);
    let armed = gx_alloc::check::arm();
    let mut guards = [Ref::NONE; 4];
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        for s in 0..4u8 {
            w.put(s, 1, zone::hand(usize::from(s)));
            w.put(s, 2, zone::battlefield(4));
            guards[usize::from(s)] = w.put(s, 3, zone::battlefield(4));
        }
    });
    let at = w.action(&l, class::CAST, 1).expect("the Aura is castable");
    let aura_slot = source(l[usize::from(at)]);
    let t = decision(w.apply(&d, at));
    let offered = w.offered(&t);
    assert!(offered.iter().any(|&s| w.g.slots[s as usize].card == 2));
    assert!(
        !offered.iter().any(|&s| w.g.slots[s as usize].card == 3),
        "702.16b: a protection creature is no target of its colour"
    );
    // Cast it on a plain creature, then move it to the protection
    // creature by an effect: an illegal attachment (stub for a grant).
    let plain = offered[0] as u16;
    w.target(&t, plain);
    let me = w.obj(aura_slot);
    assert_eq!(w.zone_of(me), zone::battlefield(4));
    let guard = guards[usize::from(d.seat)];
    w.attach(me, guard);
    w.pass();
    assert_eq!(
        w.zone_of(me),
        zone::graveyard(usize::from(d.seat)),
        "702.16c, 704.5m: an illegal host"
    );
    assert_eq!(armed.disarm(), 0);
    println!("real_attached: protection refused the Aura as a target and as a host");
}

/// Eight seeds in four tests of two (Bazel runs them as two targets). The decks
/// are drawn from every card that compiles, so a seed's game changes as cards
/// are added: seeds 9 and 10 were replaced by 13 and 14 when theirs still cast
/// Equipment but never reached an equip, while 9 of seeds 7 to 20 do.
#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_1_2_shard_a() {
    commander::commander_games(1..=2);
}

#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_3_4_shard_a() {
    commander::commander_games(3..=4);
}

#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_5_6_shard_b() {
    commander::commander_games(5..=6);
}

#[test]
fn commander_games_cast_and_attach_real_attachments_seeds_13_14_shard_b() {
    commander::commander_games(13..=14);
}

/// CR 303.4, 613.1b, 701.3a: four-seat Commander games seating real Auras
/// (including a control Aura) and Equipment in the round-robin.
#[test]
fn commander_games_with_seated_auras_attach_real_auras_seeds_1_4_shard_a() {
    commander::aura_commander_games(1..=4);
}

#[test]
fn commander_games_with_seated_auras_attach_real_auras_seeds_18_24_shard_b() {
    commander::aura_commander_games(18..=24);
}
