//! Required additional costs (sacrifice, discard, and sacrifice-or-mana choice)
//! across alternate-origin and permission casts (CR 118.3, 118.8, 118.9d,
//! 601.2b, 601.2f, 601.2h, 702.34a). Invented cards:
//!
//! - "Stub Offering Flash": `{1}{B}` instant, mandatory additional sacrifice of
//!   an artifact or creature, flashback `{2}`.
//! - "Stub Discard Flash": `{1}` instant, mandatory additional discard of 1
//!   card, flashback `{2}`.
//! - "Stub Choice Flash": `{1}` instant, additional cost choice (sacrifice a
//!   creature or pay `{2}`), flashback `{1}`.
//! - "Stub Choice Alt": `{5}` instant, alternative cost `{1}`, additional cost
//!   choice (sacrifice a creature or pay `{2}`).
//! - "Stub Free Lens": enchantment granting free casts from hand (`FREE_HAND`).
//! - "Stub Bear": 2/2 creature. "Stub Relic": artifact. "Stub Basic": land.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, INSTANT, LAND};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::legal::{Sink, class, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::player_rule::{PlayerRule, kind as rule_kind};
use gx_prog::spell::{Leg, Pips, Spell, Timing, leg};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const OFFERING: u16 = 2;
const DISCARD_FLASH: u16 = 3;
const CHOICE_FLASH: u16 = 4;
const CHOICE_ALT: u16 = 5;
const FREE_LENS: u16 = 6;
const BEAR: u16 = 7;
const RELIC: u16 = 8;
const BASIC: u16 = 9;

/// Cast-as modes (`cast::origin::FLASHBACK`, `cast::origin::FREE_HAND`).
const FLASHBACK: u8 = 8;
const FREE_HAND: u8 = 14;

const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];
const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
const FIVE: Pips = [0, 0, 0, 0, 0, 0, 0, 5];

fn artifact_or_creature() -> Filter {
    let mut f = Filter::ANY;
    let art = u128::from(ARTIFACT) << sig::TYPES;
    let cre = u128::from(CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask: art,
        want: art,
        ..Clause::default()
    };
    f.clauses[1] = Clause {
        mask: cre,
        want: cre,
        ..Clause::default()
    };
    f.n = 2;
    f.with_reads()
}

fn creature_only() -> Filter {
    let mut f = Filter::ANY;
    let cre = u128::from(CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask: cre,
        want: cre,
        ..Clause::default()
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    ret: [Op; 2],
    offering: [Casting; 2],
    discard_flash: [Casting; 2],
    choice_flash: [Casting; 2],
    choice_alt: [Casting; 2],
    lens_rules: [PlayerRule; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let sac_art_or_cre = Leg {
            kind: leg::SACRIFICE,
            n: 1,
            filter: artifact_or_creature(),
        };
        let sac_cre = Leg {
            kind: leg::SACRIFICE,
            n: 1,
            filter: creature_only(),
        };
        let discard_one = Leg {
            kind: leg::DISCARD,
            n: 1,
            filter: Filter::ANY,
        };
        Self {
            ret,
            offering: [
                Casting {
                    flags: flag::ADDITIONAL,
                    alt: sac_art_or_cre,
                    ..Default::default()
                },
                Casting {
                    flags: flag::FLASHBACK,
                    pips: TWO,
                    ..Default::default()
                },
            ],
            discard_flash: [
                Casting {
                    flags: flag::ADDITIONAL,
                    alt: discard_one,
                    ..Default::default()
                },
                Casting {
                    flags: flag::FLASHBACK,
                    pips: TWO,
                    ..Default::default()
                },
            ],
            choice_flash: [
                Casting {
                    flags: flag::CHOICE,
                    pips: TWO,
                    alt: sac_cre,
                    ..Default::default()
                },
                Casting {
                    flags: flag::FLASHBACK,
                    pips: ONE,
                    ..Default::default()
                },
            ],
            choice_alt: [
                Casting {
                    flags: flag::CHOICE,
                    pips: TWO,
                    alt: sac_cre,
                    ..Default::default()
                },
                Casting {
                    flags: flag::ALTERNATIVE,
                    pips: ONE,
                    ..Default::default()
                },
            ],
            lens_rules: [PlayerRule {
                kind: rule_kind::CAST_FROM_HAND_FREE,
                n: 0,
                filter: Filter::ANY,
            }],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost = match card {
            OFFERING => TWO,
            DISCARD_FLASH | CHOICE_FLASH => ONE,
            CHOICE_ALT => FIVE,
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            OFFERING | DISCARD_FLASH | CHOICE_FLASH | CHOICE_ALT => INSTANT,
            FREE_LENS => ENCHANTMENT,
            BEAR => CREATURE,
            RELIC => ARTIFACT,
            BASIC => LAND,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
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
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            OFFERING => &self.offering,
            DISCARD_FLASH => &self.discard_flash,
            CHOICE_FLASH => &self.choice_flash,
            CHOICE_ALT => &self.choice_alt,
            _ => &[],
        }
    }
    fn has_play_permits(&self) -> bool {
        true
    }
    fn player_rules(&self, card: u16, _: u8) -> &[PlayerRule] {
        if card == FREE_LENS {
            &self.lens_rules
        } else {
            &[]
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    placed: [u32; 4],
}

fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

fn in_grave(seat: u8, k: u32) -> u32 {
    400 + 10 * u32::from(seat) + k
}

fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

fn flash_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, FLASHBACK))
}

fn free_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, FREE_HAND))
}

fn hand_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }

    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn board(&mut self, seat: u8, card: u16) -> ObjRef {
        let k = self.placed[usize::from(seat)];
        self.placed[usize::from(seat)] += 1;
        self.put(at(seat, k), card, seat, zone::battlefield(4))
    }

    fn grave(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::graveyard(usize::from(seat));
        u32::from(self.put(in_grave(seat, k), card, seat, z).slot)
    }

    fn hand(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::hand(usize::from(seat));
        u32::from(self.put(in_hand(seat, k), card, seat, z).slot)
    }

    fn pool(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(|b| {
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n))
        });
    }

    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)].to_vec()
    }
}

/// CR 601.2b, 118.3, 118.8, 702.34a: a flashback spell whose mandatory
/// additional cost sacrifices an artifact or creature is not offered when its
/// caster controls neither, and is offered once they control either.
#[test]
fn flashback_mandatory_sacrifice_requires_candidate() {
    let mut w = World::new();
    let slot = w.grave(1, 0, OFFERING);
    w.board(1, BASIC);
    w.pool(1, 4);
    assert!(
        w.casts(1).is_empty(),
        "flashback must not be offered without an artifact or creature to sacrifice"
    );
    w.board(1, RELIC);
    assert_eq!(
        w.casts(1),
        [flash_code(slot)],
        "controlling an artifact satisfies the mandatory sacrifice"
    );
}

/// CR 601.2b, 118.3, 118.8, 702.34a: a flashback spell with a mandatory
/// additional discard cost is not offered while the caster's hand is empty,
/// and is offered once they hold a card to discard.
#[test]
fn flashback_mandatory_discard_requires_hand_card() {
    let mut w = World::new();
    let slot = w.grave(1, 0, DISCARD_FLASH);
    w.pool(1, 4);
    assert!(
        w.casts(1).is_empty(),
        "flashback must not be offered with an empty hand"
    );
    w.hand(1, 0, BASIC);
    assert_eq!(
        w.casts(1),
        [flash_code(slot)],
        "holding a card satisfies the mandatory discard"
    );
}

/// CR 601.2b, 118.3, 118.8, 118.9d: casting from hand without paying mana cost
/// (`FREE_HAND`) still enforces mandatory additional sacrifice and discard
/// costs (and the spell itself cannot pay its own discard).
#[test]
fn free_hand_permission_enforces_mandatory_additional_costs() {
    let mut w = World::new();
    w.board(1, FREE_LENS);
    let sac = w.hand(1, 0, OFFERING);
    assert!(
        w.casts(1).is_empty(),
        "FREE_HAND must not offer a spell with an unpayable sacrifice cost"
    );
    w.board(1, BEAR);
    assert_eq!(
        w.casts(1),
        [free_code(sac)],
        "controlling a creature lets FREE_HAND offer the spell with 0 mana"
    );

    let mut w2 = World::new();
    w2.board(1, FREE_LENS);
    let disc = w2.hand(1, 0, DISCARD_FLASH);
    assert!(
        w2.casts(1).is_empty(),
        "FREE_HAND must not offer a discard-cost spell when it is the only card in hand"
    );
    w2.hand(1, 1, BASIC);
    assert_eq!(
        w2.casts(1),
        [free_code(disc)],
        "another card in hand lets FREE_HAND offer the discard-cost spell"
    );
}

/// CR 601.2b, 118.8, 118.9d: a `flag::CHOICE` additional cost ("sacrifice a
/// creature or pay {2}") prices its mana surcharge into Flashback and
/// `FREE_HAND` casts when no creature is controlled, and is charged only once
/// (never doubled) when combined with an alternative cost.
#[test]
fn choice_additional_cost_surcharge_applies_once_through_origin() {
    // Flashback {1} + choice surcharge {2} = {3} without a creature.
    let mut w = World::new();
    let fb = w.grave(1, 0, CHOICE_FLASH);
    w.pool(1, 2);
    assert!(
        w.casts(1).is_empty(),
        "flashback with choice cost needs {{3}} when no creature is controlled"
    );
    w.pool(1, 1);
    assert_eq!(
        w.casts(1),
        [flash_code(fb)],
        "{{3}} pays flashback {{1}} plus choice surcharge {{2}}"
    );

    // FREE_HAND {0} + choice surcharge {2} = {2} without a creature.
    let mut w2 = World::new();
    w2.board(1, FREE_LENS);
    let fh = w2.hand(1, 0, CHOICE_FLASH);
    w2.pool(1, 1);
    assert!(
        w2.casts(1).is_empty(),
        "FREE_HAND with choice cost needs {{2}} when no creature is controlled"
    );
    w2.pool(1, 1);
    assert_eq!(
        w2.casts(1),
        [free_code(fh)],
        "{{2}} pays FREE_HAND plus choice surcharge {{2}}"
    );

    // Alternative cost {1} (printed {5}) + choice surcharge {2} = {3}, not {5}.
    let mut w3 = World::new();
    let alt = w3.hand(1, 0, CHOICE_ALT);
    w3.pool(1, 2);
    assert!(
        w3.casts(1).is_empty(),
        "alt cost {{1}} + choice surcharge {{2}} is not payable with {{2}}"
    );
    w3.pool(1, 1);
    assert_eq!(
        w3.casts(1),
        [hand_code(alt)],
        "choice surcharge must be added once ({{3}}), not doubled ({{5}})"
    );
}
