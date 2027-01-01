//! The static damage replacements and preventions of M1P-8a (CR 614.1a,
//! 615.1a, 616.1), run as the real compiled definitions: the doublers of
//! Oracle ids 321b5cc6 (a source you control onto an opponent or their
//! permanents) and 7c340a39 (a creature you control onto anything), the "to and
//! by this" combat prevention of 3a2bb47d and the noncombat prevention of
//! other creatures you control of 291c7abf. Each `Repl` below is exactly what
//! `gx-front`'s `damage_replacements` test lowers that card to, compiled by
//! `gx-compile`; the program serves those rows.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as c;
use gx_core::replace::{self, Chosen, Phase1, Rows, result};
use gx_ir::ability::{
    Ability, CounterRider, DamageClass, DamageThen, DrawnInstead, Repl,
};
use gx_ir::card::Card;
use gx_ir::filter::{CardType, Colour, Filter, ObjRef as IrRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_state::event::emit::{DEALT_COMBAT, DEALT_UNPREVENTABLE};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{self, ReplDef};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The cards the program serves; `UNIT` is a vanilla creature.
const OPP_DOUBLER: u16 = 1;
const BIG_DOUBLER: u16 = 2;
const TO_AND_BY: u16 = 3;
const NONCOMBAT: u16 = 4;
const UNIT: u16 = 5;
const HOST_AURA: u16 = 6;
const YOUR_FOG: u16 = 7;
const RED_PLUS: u16 = 8;
const RED_INSTANT: u16 = 9;
const RED_SORCERY: u16 = 10;
const BLUE_INSTANT: u16 = 11;
const RED_PW: u16 = 12;
const BLUE_PW: u16 = 13;
const RED_CREATURE: u16 = 14;
const DRAW_TWO: u16 = 15;
const CANT_DRAW: u16 = 16;
const THAT_MANY: u16 = 17;
const EXILES: u16 = 18;

/// The rows a card's static `Repl`s compile to, as the view reads them, and the filters they name.
#[derive(Default)]
struct Served {
    defs: Vec<ReplDef>,
    filters: Vec<gx_prog::filter::Filter>,
}

fn defs_of(r: Repl) -> Served {
    all_of(vec![r])
}

fn all_of(rs: Vec<Repl>) -> Served {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: rs.into_iter().map(Ability::Replacement).collect(),
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let defs = (row.repl.iter())
        .map(|d| ReplDef {
            kind: match d.kind {
                c::kind::DAMAGE_DEALT => K::DamageDealt,
                c::kind::DRAW => K::Draw,
                k => panic!("kind {k}"),
            },
            zq: d.zq,
            qualifier: d.qualifier,
            class: d.class,
            flags: d.flags,
            routine: d.routine,
            affected: d.affected,
            source: d.source,
        })
        .collect();
    Served {
        defs,
        filters: row.repl_filters,
    }
}

fn me() -> Filter {
    Filter::SameObject(IrRef::Source)
}

fn creature() -> Filter {
    Filter::Type(CardType::Creature)
}

fn you() -> Filter {
    Filter::Controller(Relation::You)
}

struct Prog {
    opp: Served,
    creature: Served,
    to_and_by: Served,
    noncombat: Served,
    host: Served,
    creatures_fog: Served,
    red_plus: Served,
    draw_two: Served,
    cant_draw: Served,
    that_many: Served,
    exiles: Served,
}

impl Prog {
    fn new() -> Prog {
        Prog {
            opp: defs_of(Repl::DamageMultiply {
                sources: you(),
                objects: Filter::Controller(Relation::Opponent),
                players: PlayerSet::Opponents(PlayerRef::You),
                factor: 2,
            }),
            creature: defs_of(Repl::DamageMultiply {
                sources: Filter::AllOf(vec![creature(), you()]),
                objects: Filter::Any,
                players: PlayerSet::All,
                factor: 2,
            }),
            to_and_by: defs_of(Repl::PreventDamage {
                sources: me(),
                objects: me(),
                players: Some(PlayerSet::All),
                kind: DamageClass::Combat,
            }),
            host: defs_of(Repl::PreventDamage {
                sources: Filter::SameObject(IrRef::AttachedToSource),
                objects: Filter::SameObject(IrRef::AttachedToSource),
                players: Some(PlayerSet::All),
                kind: DamageClass::Combat,
            }),
            noncombat: defs_of(Repl::PreventDamage {
                sources: Filter::Any,
                objects: Filter::AllOf(vec![creature(), you(), Filter::Not(Box::new(me()))]),
                players: None,
                kind: DamageClass::Noncombat,
            }),
            creatures_fog: all_of(vec![
                Repl::PreventDamage {
                    sources: Filter::Any,
                    objects: Filter::AllOf(vec![creature(), you()]),
                    players: None,
                    kind: DamageClass::Combat,
                },
                Repl::PreventDamage {
                    sources: Filter::AllOf(vec![creature(), you(), Filter::Zone(Zone::Battlefield)]),
                    objects: Filter::Any,
                    players: Some(PlayerSet::All),
                    kind: DamageClass::Combat,
                },
            ]),
            red_plus: all_of(vec![
                Repl::DamagePlus {
                    sources: Filter::AllOf(vec![
                        Filter::Colour(Colour::R),
                        Filter::AnyOf(vec![
                            Filter::Type(CardType::Instant),
                            Filter::Type(CardType::Sorcery),
                        ]),
                        you(),
                        Filter::Zone(Zone::Stack),
                    ]),
                    objects: Filter::Any,
                    players: PlayerSet::All,
                    kind: DamageClass::Any,
                    amount: 2,
                },
                Repl::DamagePlus {
                    sources: Filter::AllOf(vec![
                        Filter::Type(CardType::Planeswalker),
                        Filter::Colour(Colour::R),
                        you(),
                        Filter::Zone(Zone::Battlefield),
                    ]),
                    objects: Filter::Any,
                    players: PlayerSet::All,
                    kind: DamageClass::Any,
                    amount: 2,
                },
            ]),
            draw_two: defs_of(Repl::DrawInstead {
                players: PlayerSet::One(PlayerRef::You),
                later: false,
                instead: DrawnInstead::Draw(2),
                optional: false,
            }),
            cant_draw: Served {
                defs: vec![ReplDef {
                kind: K::Draw,
                zq: 0,
                qualifier: repl_index::qual::ANY,
                class: repl_index::class::CANT,
                flags: 0,
                routine: repl_index::routine::code(repl_index::routine::DROP, 0),
                affected: repl_index::filter::ANY,
                source: repl_index::filter::ANY,
                }],
                ..Served::default()
            },
            that_many: defs_of(Repl::PreventDamageCounters {
                objects: me(),
                kind: DamageClass::Any,
                rider: CounterRider::PutThatMany,
            }),
            exiles: defs_of(Repl::PreventDamageThen {
                you: false,
                kind: DamageClass::Combat,
                then: DamageThen::ExileTop,
            }),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (card_types, colours) = match card {
            RED_INSTANT => (types::INSTANT, 1 << 3),
            RED_SORCERY => (types::SORCERY, 1 << 3),
            BLUE_INSTANT => (types::INSTANT, 1 << 1),
            RED_PW => (types::PLANESWALKER, 1 << 3),
            BLUE_PW => (types::PLANESWALKER, 1 << 1),
            RED_CREATURE => (types::CREATURE, 1 << 3),
            _ => (types::CREATURE, 0),
        };
        Face {
            types: card_types,
            colours,
            power: 2,
            toughness: 3,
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
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        self.served(card).map_or(&[], |s| &s.defs)
    }
    fn repl_filter(&self, card: u16, _: u8, k: u16) -> Option<&gx_prog::filter::Filter> {
        self.served(card)?.filters.get(usize::from(k))
    }
}

impl Prog {
    fn served(&self, card: u16) -> Option<&Served> {
        Some(match card {
            OPP_DOUBLER => &self.opp,
            BIG_DOUBLER => &self.creature,
            TO_AND_BY => &self.to_and_by,
            NONCOMBAT => &self.noncombat,
            HOST_AURA => &self.host,
            YOUR_FOG => &self.creatures_fog,
            RED_PLUS => &self.red_plus,
            DRAW_TWO => &self.draw_two,
            CANT_DRAW => &self.cant_draw,
            THAT_MANY => &self.that_many,
            EXILES => &self.exiles,
            _ => return None,
        })
    }
}

struct World {
    prog: Prog,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next_slot: u32,
}

/// What phase 1 left of one damage event.
#[derive(Debug, PartialEq, Eq)]
struct Left {
    /// The amount left, `None` when the event is gone.
    amount: Option<u32>,
    /// Whom the event asked to order the replacements, once per choice.
    asked: Vec<u8>,
    /// The result bits.
    result: u8,
}

impl World {
    fn new() -> Self {
        Self {
            prog: Prog::new(),
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next_slot: 0,
        }
    }

    /// `card` on the battlefield under `seat`.
    fn create(&mut self, seat: u8, card: u16) -> ObjRef {
        self.create_in(seat, card, zone::battlefield(4))
    }

    /// `card` in zone `z` under `seat`.
    fn create_in(&mut self, seat: u8, card: u16, z: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(z, Pos::Bottom);
        let b = u32::from(card) | u32::from(seat) << 24;
        let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(b);
        let r = emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
        self.g.slots[usize::from(r.slot)].set_controller(seat);
        r
    }

    /// Runs phase 1 over one `DamageDealt` of `n` from `src` to `to` (an
    /// object or a seat number), taking the `pick`th candidate at each
    /// choice (the lowest entry index first when `pick` is 0).
    fn deal(&mut self, src: ObjRef, to: u32, n: u32, combat: bool, pick: usize) -> Left {
        let flags = if combat { DEALT_COMBAT } else { 0 };
        let (rows, asked, result) = self.batch(&[damage(src, to, n, flags)], pick);
        Left {
            amount: rows.first().map(Event::c),
            asked,
            result,
        }
    }

    /// The rows phase 1 leaves of the batch `evs`, whom it asked, and its result bits.
    fn batch(&mut self, evs: &[Event], pick: usize) -> (Vec<Event>, Vec<u8>, u8) {
        let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
        let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows::over(gx_view::derive::ReplBuf {
            ev: &mut repl_ev,
            applied: &mut repl_app,
        });
        for ev in evs {
            rows.push(*ev).expect("push");
        }
        let mut asked = Vec::new();
        let mut chosen = None;
        for _ in 0..8 {
            let mut pcx = PullCx::new(&self.prog, &mut *self.x);
            match replace::phase1(&mut *self.g, &mut *self.d, &mut pcx, &mut rows, 0, chosen)
                .expect("phase1")
            {
                Phase1::Done => break,
                Phase1::Ahead { .. } => panic!("no token is created here"),
                Phase1::Choose { cand, decider, .. } => {
                    asked.push(decider);
                    let mut left = cand;
                    let mut entries = Vec::new();
                    while let Some(i) = repl_index::first(&left) {
                        repl_index::remove(&mut left, i);
                        entries.push(i);
                    }
                    let entry = *entries.get(pick).expect("a candidate to pick");
                    chosen = Some(Chosen {
                        entry: u16::try_from(entry).expect("entry id"),
                        amount: 0,
                    });
                }
            }
        }
        (rows.ev[..rows.n].to_vec(), asked, rows.result)
    }

    fn seat(s: u8) -> u32 {
        u32::from(s)
    }
}

/// One `DamageDealt` of `n` from `src` to `to`, an object or a seat number.
fn damage(src: ObjRef, to: u32, n: u32, flags: u8) -> Event {
    Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(to)
        .with_c(n)
        .with_flags(flags)
}

/// CR 614.1a: a source you control deals double damage to an opponent, and to
/// a permanent an opponent controls.
#[test]
fn the_source_doubler_doubles_onto_opponents() {
    let mut w = World::new();
    w.create(0, OPP_DOUBLER);
    let mine = w.create(0, UNIT);
    let theirs = w.create(1, UNIT);
    let to_player = w.deal(mine, World::seat(1), 3, true, 0);
    assert_eq!(to_player.amount, Some(6));
    assert_eq!(to_player.result & result::MODIFIED, result::MODIFIED);
    assert_eq!(w.deal(mine, theirs.to_u32(), 3, false, 0).amount, Some(6));
}

/// The scoped bug: the doubler is for opponents only, so damage to its own
/// controller or their permanents, and damage from an opponent's source, is
/// dealt as it was.
#[test]
fn the_source_doubler_leaves_your_own_and_their_sources() {
    let mut w = World::new();
    w.create(0, OPP_DOUBLER);
    let mine = w.create(0, UNIT);
    let other_mine = w.create(0, UNIT);
    let theirs = w.create(1, UNIT);
    assert_eq!(w.deal(mine, World::seat(0), 3, true, 0).amount, Some(3));
    assert_eq!(
        w.deal(mine, other_mine.to_u32(), 3, false, 0).amount,
        Some(3)
    );
    assert_eq!(w.deal(theirs, World::seat(0), 3, true, 0).amount, Some(3));
    assert_eq!(
        w.deal(theirs, mine.to_u32(), 3, true, 0).amount,
        Some(3),
        "an opponent's source is not yours"
    );
}

/// CR 614.1a: a creature you control deals double damage to anyone, its
/// controller included; an opponent's creature does not, nor does a source
/// that is not a creature.
#[test]
fn the_creature_doubler_doubles_creature_damage() {
    let mut w = World::new();
    w.create(0, BIG_DOUBLER);
    let mine = w.create(0, UNIT);
    let theirs = w.create(1, UNIT);
    assert_eq!(w.deal(mine, World::seat(1), 2, true, 0).amount, Some(4));
    assert_eq!(w.deal(mine, World::seat(0), 2, false, 0).amount, Some(4));
    assert_eq!(w.deal(mine, theirs.to_u32(), 2, true, 0).amount, Some(4));
    assert_eq!(w.deal(theirs, World::seat(0), 2, true, 0).amount, Some(2));
}

/// CR 616.1, 614.1a: two doublers on one event multiply to x4; the
/// replacements are ordered by the affected player, who is asked once.
#[test]
fn two_doublers_give_four_ordered_by_the_affected_player() {
    let mut w = World::new();
    w.create(0, OPP_DOUBLER);
    w.create(0, BIG_DOUBLER);
    let mine = w.create(0, UNIT);
    for pick in [0, 1] {
        let got = w.deal(mine, World::seat(2), 3, true, pick);
        assert_eq!(got.amount, Some(12), "pick {pick}");
        assert_eq!(got.asked, [2], "the damaged player orders them");
    }
    // Damage to an opponent's permanent is ordered by its controller.
    let theirs = w.create(3, UNIT);
    let got = w.deal(mine, theirs.to_u32(), 1, false, 0);
    assert_eq!((got.amount, got.asked), (Some(4), vec![3]));
}

/// One doubler alone applies without a question.
#[test]
fn one_doubler_asks_nothing() {
    let mut w = World::new();
    w.create(0, BIG_DOUBLER);
    let mine = w.create(0, UNIT);
    let got = w.deal(mine, World::seat(1), 3, true, 0);
    assert_eq!((got.amount, got.asked), (Some(6), vec![]));
}

/// CR 615.1a, 120.2: noncombat damage to other creatures you control is
/// prevented; combat damage to them, damage to the source itself, to your
/// player, and to an opponent's creature is not.
#[test]
fn the_noncombat_prevention_stops_noncombat_damage_to_others() {
    let mut w = World::new();
    let shield = w.create(0, NONCOMBAT);
    let mine = w.create(0, UNIT);
    let theirs = w.create(1, UNIT);
    let hit = w.create(1, UNIT);
    let stopped = w.deal(hit, mine.to_u32(), 3, false, 0);
    assert_eq!(stopped.amount, None);
    assert_eq!(stopped.result & result::PREVENTED, result::PREVENTED);
    assert_eq!(
        w.deal(hit, mine.to_u32(), 3, true, 0).amount,
        Some(3),
        "combat damage is not stopped"
    );
    assert_eq!(
        w.deal(hit, shield.to_u32(), 3, false, 0).amount,
        Some(3),
        "other creatures only"
    );
    assert_eq!(w.deal(hit, World::seat(0), 3, false, 0).amount, Some(3));
    assert_eq!(
        w.deal(mine, theirs.to_u32(), 3, false, 0).amount,
        Some(3),
        "an opponent's creature is not covered"
    );
}

/// CR 615.1a, 510.2: "to and by this" prevents combat damage dealt to it and
/// combat damage it deals, to a creature or a player, and nothing else.
#[test]
fn to_and_by_this_prevents_both_directions_of_combat_damage_only() {
    let mut w = World::new();
    let fog = w.create(0, TO_AND_BY);
    let other = w.create(1, UNIT);
    let third = w.create(1, UNIT);
    assert_eq!(w.deal(other, fog.to_u32(), 3, true, 0).amount, None);
    assert_eq!(w.deal(fog, other.to_u32(), 3, true, 0).amount, None);
    assert_eq!(w.deal(fog, World::seat(1), 3, true, 0).amount, None);
    assert_eq!(
        w.deal(other, fog.to_u32(), 3, false, 0).amount,
        Some(3),
        "noncombat damage to it is dealt"
    );
    assert_eq!(
        w.deal(fog, other.to_u32(), 3, false, 0).amount,
        Some(3),
        "noncombat damage by it is dealt"
    );
    assert_eq!(
        w.deal(other, third.to_u32(), 3, true, 0).amount,
        Some(3),
        "damage between others is dealt"
    );
}

/// CR 615.1a, 303.4: "prevent all combat damage that would be dealt to and
/// dealt by enchanted creature" (the `Either` of two events, two rows) stops
/// combat damage to and by the creature the source is attached to, and nothing
/// else.
#[test]
fn to_and_by_the_host_prevents_both_directions_of_combat_damage_only() {
    let mut w = World::new();
    let aura = w.create(0, HOST_AURA);
    let host = w.create(1, UNIT);
    let other = w.create(1, UNIT);
    w.g.slots[usize::from(aura.slot)].attached = host.to_u32();
    assert_eq!(w.deal(other, host.to_u32(), 3, true, 0).amount, None);
    assert_eq!(w.deal(host, other.to_u32(), 3, true, 0).amount, None);
    assert_eq!(w.deal(host, World::seat(0), 3, true, 0).amount, None);
    assert_eq!(
        w.deal(other, host.to_u32(), 3, false, 0).amount,
        Some(3),
        "noncombat damage to the host is dealt"
    );
    assert_eq!(
        w.deal(host, other.to_u32(), 3, false, 0).amount,
        Some(3),
        "noncombat damage by the host is dealt"
    );
    assert_eq!(
        w.deal(other, aura.to_u32(), 3, true, 0).amount,
        Some(3),
        "the aura itself is not the host"
    );
    assert_eq!(
        w.deal(aura, other.to_u32(), 3, true, 0).amount,
        Some(3),
        "damage by the aura is not damage by the host"
    );
    w.g.slots[usize::from(aura.slot)].attached = ObjRef::NONE.to_u32();
    assert_eq!(
        w.deal(host, other.to_u32(), 3, true, 0).amount,
        Some(3),
        "unattached, it names no host"
    );
}

/// CR 616.1: a doubler and a prevention on one event are ordered by the
/// affected object's controller, who is asked; either order ends with the
/// damage prevented (a prevented amount doubled or not is none).
#[test]
fn a_doubler_and_a_prevention_are_ordered_by_the_affected_player() {
    let mut w = World::new();
    w.create(0, OPP_DOUBLER);
    w.create(1, NONCOMBAT);
    let mine = w.create(0, UNIT);
    let theirs = w.create(1, UNIT);
    for pick in [0, 1] {
        let got = w.deal(mine, theirs.to_u32(), 3, false, pick);
        assert_eq!(got.asked, [1], "its controller orders them (pick {pick})");
        assert_eq!(got.amount, None, "prevented (pick {pick})");
    }
    // Combat damage: the prevention does not apply, so only the doubler does.
    let got = w.deal(mine, theirs.to_u32(), 3, true, 0);
    assert_eq!((got.amount, got.asked), (Some(6), vec![]));
}

/// CR 614.1, 615.1a, 510.2: "prevent all combat damage that would be dealt to
/// and dealt by creatures you control" (two `PreventDamage` registrations from
/// `ReplacementEvent::Either`) prevents combat damage in both directions for
/// your creatures, while leaving noncombat damage, damage to you, and combat
/// damage between opponents' creatures untouched.
#[test]
fn to_and_by_creatures_you_control_prevents_both_directions_of_combat_damage() {
    let mut w = World::new();
    w.create(0, YOUR_FOG);
    let mine = w.create(0, UNIT);
    let foe_a = w.create(1, UNIT);
    let foe_b = w.create(2, UNIT);
    assert_eq!(w.deal(foe_a, mine.to_u32(), 3, true, 0).amount, None);
    assert_eq!(w.deal(mine, foe_a.to_u32(), 3, true, 0).amount, None);
    assert_eq!(w.deal(mine, World::seat(1), 3, true, 0).amount, None);
    assert_eq!(
        w.deal(foe_a, mine.to_u32(), 3, false, 0).amount,
        Some(3),
        "noncombat damage to your creature is dealt"
    );
    assert_eq!(
        w.deal(mine, foe_a.to_u32(), 3, false, 0).amount,
        Some(3),
        "noncombat damage by your creature is dealt"
    );
    assert_eq!(
        w.deal(foe_a, World::seat(0), 3, true, 0).amount,
        Some(3),
        "combat damage to you (the player) is dealt"
    );
    assert_eq!(
        w.deal(foe_a, foe_b.to_u32(), 3, true, 0).amount,
        Some(3),
        "combat damage between opponents' creatures is dealt"
    );
}

/// CR 614.1a, 614.6, 616.1: "if a red instant or sorcery spell you control or
/// a red planeswalker you control would deal damage to a permanent or player,
/// it deals that much damage plus 2 instead" (`ReplacementEvent::Either`, two
/// `Repl::DamagePlus` rows) adds 2 only for matching sources and lets the
/// affected player order it with a doubler.
#[test]
fn red_spell_or_planeswalker_plus_two_adds_only_for_matching_sources() {
    let mut w = World::new();
    w.create(0, RED_PLUS);
    let (bf, stack, gy0) = (zone::battlefield(4), zone::stack(4), zone::graveyard(0));
    let target = w.create(1, UNIT);
    let own_red_inst = w.create_in(0, RED_INSTANT, stack);
    let own_red_sorc = w.create_in(0, RED_SORCERY, stack);
    let own_red_pw = w.create_in(0, RED_PW, bf);
    let own_blue_inst = w.create_in(0, BLUE_INSTANT, stack);
    let foe_red_inst = w.create_in(1, RED_INSTANT, stack);
    let own_red_cr = w.create_in(0, RED_CREATURE, bf);
    let own_blue_pw = w.create_in(0, BLUE_PW, bf);
    let foe_red_pw = w.create_in(1, RED_PW, bf);
    let gy_red_inst = w.create_in(0, RED_INSTANT, gy0);
    let stack_red_pw = w.create_in(0, RED_PW, stack);

    assert_eq!(
        w.deal(own_red_inst, World::seat(1), 3, false, 0).amount,
        Some(5)
    );
    assert_eq!(
        w.deal(own_red_inst, target.to_u32(), 3, false, 0).amount,
        Some(5)
    );
    assert_eq!(
        w.deal(own_red_sorc, World::seat(1), 2, false, 0).amount,
        Some(4)
    );
    assert_eq!(
        w.deal(own_red_pw, World::seat(1), 1, false, 0).amount,
        Some(3)
    );
    assert_eq!(
        w.deal(own_red_pw, target.to_u32(), 1, false, 0).amount,
        Some(3)
    );

    assert_eq!(
        w.deal(own_blue_inst, World::seat(1), 3, false, 0).amount,
        Some(3)
    );
    assert_eq!(
        w.deal(foe_red_inst, World::seat(0), 3, false, 0).amount,
        Some(3)
    );
    assert_eq!(
        w.deal(own_red_cr, World::seat(1), 2, true, 0).amount,
        Some(2)
    );
    assert_eq!(
        w.deal(own_blue_pw, World::seat(1), 1, false, 0).amount,
        Some(1)
    );
    assert_eq!(
        w.deal(foe_red_pw, World::seat(0), 1, false, 0).amount,
        Some(1)
    );
    assert_eq!(
        w.deal(gy_red_inst, World::seat(1), 2, false, 0).amount,
        Some(2)
    );
    assert_eq!(
        w.deal(stack_red_pw, World::seat(1), 2, false, 0).amount,
        Some(2)
    );

    // CR 616.1: with a doubler too, the affected player chooses +2 then x2 (10) or x2 then +2 (8).
    w.create(0, OPP_DOUBLER);
    let first = w.deal(own_red_inst, World::seat(1), 3, false, 0);
    let second = w.deal(own_red_inst, World::seat(1), 3, false, 1);
    assert_eq!(first.asked, [1]);
    assert_eq!(second.asked, [1]);
    let mut totals = [first.amount.unwrap(), second.amount.unwrap()];
    totals.sort();
    assert_eq!(totals, [8, 10]);
}

/// CR 101.2, 614.17, 614.11: a "can't draw" rule stops a draw before a
/// "draw two instead" replacement can apply, with no choice asked.
#[test]
fn cant_draw_beats_draw_two_instead() {
    let mut w = World::new();
    w.create(0, DRAW_TWO);
    let run = |w: &mut World| {
        let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
        let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows::over(gx_view::derive::ReplBuf {
            ev: &mut repl_ev,
            applied: &mut repl_app,
        });
        rows.push(Event::draw(0, 0, 0)).expect("push");
        let mut pcx = PullCx::new(&w.prog, &mut *w.x);
        let p = replace::phase1(&mut *w.g, &mut *w.d, &mut pcx, &mut rows, 0, None)
            .expect("phase1");
        (p, rows.n)
    };
    // CR 121.2: the first draw is made before the second is looked at. Nothing is asked for it.
    let second = Phase1::Choose {
        cursor: 1,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    };
    assert_eq!(run(&mut w), (second, 2));
    w.create(1, CANT_DRAW);
    assert_eq!(run(&mut w), (Phase1::Done, 0));
}

/// CR 615.12, 615.5, 510.2: "that many" counters after a prevention are put for all the damage of
/// one time in one event, also for the part of it that can't be prevented, which stays.
#[test]
fn that_many_counters_count_simultaneous_damage_that_cant_be_prevented() {
    let mut w = World::new();
    let hurt = w.create(0, THAT_MANY);
    let (a, b) = (w.create(1, UNIT), w.create(1, UNIT));
    let to = hurt.to_u32();
    for (first, second) in [
        (DEALT_UNPREVENTABLE, DEALT_UNPREVENTABLE),
        (0, DEALT_UNPREVENTABLE),
        (DEALT_UNPREVENTABLE, 0),
        (0, 0),
    ] {
        let evs = [damage(a, to, 2, first), damage(b, to, 3, second)];
        let (rows, asked, _) = w.batch(&evs, 0);
        let put: Vec<_> = rows
            .iter()
            .filter(|r| r.event_kind() == Some(K::AddCounters))
            .map(|r| (r.a, r.c() >> 8))
            .collect();
        assert_eq!(put, [(to, 5)], "{first} {second}");
        let stay: u32 = rows
            .iter()
            .filter(|r| r.event_kind() == Some(K::DamageDealt))
            .map(Event::c)
            .sum();
        let left = |f: u8, n| if f == DEALT_UNPREVENTABLE { n } else { 0 };
        assert_eq!(stay, left(first, 2) + left(second, 3));
        assert!(asked.is_empty());
    }
}

/// CR 615.12: combat damage that can't be prevented is dealt, and "exile that many cards from the
/// top of your library" is still done.
#[test]
fn that_many_cards_are_exiled_for_combat_damage_that_cant_be_prevented() {
    let mut w = World::new();
    let hurt = w.create(0, EXILES);
    let from = w.create(1, UNIT);
    let library: Vec<_> = (0..4)
        .map(|_| w.create_in(0, UNIT, zone::library(0)).to_u32())
        .collect();
    let flags = DEALT_COMBAT | DEALT_UNPREVENTABLE;
    let (rows, _, _) = w.batch(&[damage(from, hurt.to_u32(), 2, flags)], 0);
    assert_eq!((rows[0].event_kind(), rows[0].c()), (Some(K::DamageDealt), 2));
    let moves = |r: &&Event| r.event_kind() == Some(K::ZoneMove);
    let moved: Vec<_> = rows.iter().filter(moves).map(|r| r.a).collect();
    assert_eq!(moved.len(), 2);
    assert!(moved.iter().all(|o| library.contains(o)));
}
