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
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, code, operand};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::player_rule::{PlayerRule, kind as rule_kind};
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::{self, ReplDef};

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
const LIFE_SPELL: u16 = 10;
const TAP_SPELL: u16 = 11;
const BOUNCE_SPELL: u16 = 12;
const EXILE_PERM: u16 = 13;
const EXILE_HAND: u16 = 14;
const EXILE_YARD: u16 = 15;
const RETURN_YARD: u16 = 16;
const ELF: u16 = 17;
const CANT_LOSE: u16 = 18;
const GREEN: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
const GREEN_CONST: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const CANT_LOSE_DEFS: [ReplDef; 1] = [ReplDef {
    kind: K::LoseLife,
    zq: 0,
    qualifier: 0,
    class: repl_index::class::CANT,
    flags: 0,
    routine: repl_index::routine::code(repl_index::routine::DROP, 0),
    affected: repl_index::filter::YOU,
    source: repl_index::filter::ANY,
}];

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

fn type_only(ty: u16) -> Filter {
    let mut f = Filter::ANY;
    let bits = u128::from(ty) << sig::TYPES;
    f.clauses[0] = Clause {
        mask: bits,
        want: bits,
        ..Clause::default()
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    ret: [Op; 2],
    add_g: [Op; 3],
    offering: [Casting; 2],
    discard_flash: [Casting; 2],
    choice_flash: [Casting; 3],
    choice_alt: [Casting; 3],
    extra: [[Casting; 2]; 7],
    lens_rules: [PlayerRule; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_g = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        let addl = |kind, n, filter| Casting {
            flags: flag::ADDITIONAL,
            alt: Leg { kind, n, filter },
            ..Default::default()
        };
        let one = |k, n, f| [addl(k, n, f), Casting::NONE];
        let fb = Casting {
            flags: flag::FLASHBACK,
            pips: ONE,
            ..Default::default()
        };
        let sac_art_or_cre = Leg {
            kind: leg::SACRIFICE,
            n: 1,
            filter: artifact_or_creature(),
        };
        let sac_cre = Leg {
            kind: leg::SACRIFICE,
            n: 1,
            filter: type_only(CREATURE),
        };
        let discard_one = Leg {
            kind: leg::DISCARD,
            n: 1,
            filter: Filter::ANY,
        };
        Self {
            ret,
            add_g,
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
                    alt: sac_cre,
                    ..Default::default()
                },
                Casting {
                    flags: flag::CHOICE,
                    pips: TWO,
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
                    alt: sac_cre,
                    ..Default::default()
                },
                Casting {
                    flags: flag::CHOICE,
                    pips: TWO,
                    ..Default::default()
                },
                Casting {
                    flags: flag::ALTERNATIVE,
                    pips: ONE,
                    ..Default::default()
                },
            ],
            extra: [
                one(leg::LIFE, 3, Filter::ANY),
                one(leg::TAP_UNTAPPED, 1, type_only(CREATURE)),
                one(leg::MOVE, 1, type_only(LAND)),
                one(leg::MOVE_EXILE, 1, type_only(CREATURE)),
                one(spell_legs::EXILE_FROM_HAND, 1, type_only(INSTANT)),
                [addl(spell_legs::EXILE_FROM_GRAVEYARD, 1, Filter::ANY), fb],
                one(spell_legs::RETURN_FROM_GRAVEYARD, 1, Filter::ANY),
            ],
            lens_rules: [PlayerRule {
                kind: rule_kind::CAST_FROM_HAND_FREE,
                n: 0,
                filter: Filter::ANY,
            }],
        }
    }

    fn mana_ab(&self, routine: u16) -> Ability<'_> {
        let effect = Spell {
            ops: &self.add_g,
            consts: &GREEN_CONST,
            routine,
            ..Spell::EMPTY
        };
        Ability {
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect,
            ..Ability::default()
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost = match card {
            OFFERING => TWO,
            DISCARD_FLASH | CHOICE_FLASH | LIFE_SPELL | EXILE_PERM | EXILE_HAND | EXILE_YARD
            | RETURN_YARD => ONE,
            TAP_SPELL | BOUNCE_SPELL => GREEN,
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
            OFFERING | DISCARD_FLASH | CHOICE_FLASH | CHOICE_ALT | LIFE_SPELL..=RETURN_YARD => {
                INSTANT
            }
            FREE_LENS => ENCHANTMENT,
            BEAR | ELF | CANT_LOSE => CREATURE,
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
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (i == 0 && matches!(card, ELF | BASIC)).then(|| self.mana_ab(200 + card))
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        matches!(r.checked_sub(200), Some(ELF | BASIC)).then(|| self.mana_ab(r))
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        if card == CANT_LOSE {
            &CANT_LOSE_DEFS
        } else {
            &[]
        }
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
            LIFE_SPELL..=RETURN_YARD => {
                let r = &self.extra[usize::from(card - LIFE_SPELL)];
                &r[..if card == EXILE_YARD { 2 } else { 1 }]
            }
            _ => &[],
        }
    }
    fn has_player_rules(&self) -> bool {
        true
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

fn pick_code(slot: u16) -> u32 {
    code(class::CHOOSE, u32::from(slot) + operand::OBJECT_BASE)
}

impl World {
    fn new() -> Self {
        Self::with_opts(40, false)
    }

    fn with_opts(life: u32, autopay: bool) -> Self {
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
                life,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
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

    fn board_perm(&mut self, owner: u8, card: u16, sick: bool) -> ObjRef {
        let o = self.board(owner, card);
        self.g.slots[usize::from(o.slot)].set_controller(0);
        if !sick {
            self.g.slots[usize::from(o.slot)].status &= !status::SICK;
        }
        o
    }

    fn step_ans(&mut self, ans: Option<(u32, u16)>) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let o = match ans {
            None => step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env),
            Some((t, i)) => {
                apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, t, i)
            }
        };
        assert_eq!(armed.disarm(), 0);
        let Outcome::Decision(d) = o.unwrap() else {
            panic!("expected Decision");
        };
        d
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut out = Vec::with_capacity(usize::from(d.count));
        let armed = gx_alloc::check::arm();
        for i in 0..d.count {
            out.push(self.with(|cx| {
                let f = cx.frame(d.frame).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
            }));
        }
        assert_eq!(armed.disarm(), 0);
        out
    }

    fn choose(&mut self, d: &Decision, want: u32) -> Decision {
        let i = self.codes(d).iter().position(|&c| c == want).expect("code");
        self.step_ans(Some((d.tag, i as u16)))
    }

    fn main1(&mut self) -> Decision {
        let mut d = self.step_ans(None);
        for _ in 0..4000 {
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return d;
            }
            d = self.step_ans(Some((d.tag, 0)));
        }
        panic!("no main 1");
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

/// CR 119.4, 119.8, 302.6, 601.2b, 601.2g, 601.2h: required pay-life and
/// tap-untapped costs enforce payability (including life-loss prohibition and
/// mana-source reservation) and pay when cast.
#[test]
fn required_life_and_tap_costs_list_and_pay() {
    for (life, cant_lose) in [(2, false), (20, true)] {
        let mut w = World::with_opts(life, true);
        w.hand(0, 0, LIFE_SPELL);
        w.board_perm(0, BASIC, false);
        if cant_lose {
            w.board_perm(0, CANT_LOSE, false);
        }
        assert!(w.casts(0).is_empty());
    }
    for (life, autopay, want) in [(20, false, 17), (3, true, 0)] {
        let mut w = World::with_opts(life, autopay);
        let spell = w.hand(0, 0, LIFE_SPELL);
        w.board_perm(0, BASIC, false);
        let d = w.main1();
        let mut d = w.choose(&d, hand_code(spell));
        if !autopay {
            let m = w.codes(&d)[0];
            d = w.choose(&d, m);
        }
        assert_eq!((d.kind, w.g.seats[0].life), (DecisionKind::Priority, want));
        // At 0 life, CR 704.5a/800.4a removes the losing seat's spell before priority.
        let want_z = if want > 0 { zone::stack(4) } else { zone::NONE };
        assert_eq!(w.g.slots[spell as usize].zone, want_z);
    }
    let mut w = World::with_opts(20, true);
    let spell = w.hand(0, 0, TAP_SPELL);
    let elf = w.board_perm(0, ELF, false);
    assert!(w.casts(0).is_empty());
    let bear = w.board_perm(0, BEAR, true);
    let d = w.main1();
    let d = w.choose(&d, hand_code(spell));
    assert_eq!(w.codes(&d), [pick_code(bear.slot)]);
    let d = w.choose(&d, pick_code(bear.slot));
    assert_eq!(d.kind, DecisionKind::Priority);
    let s = &w.g.slots;
    assert_ne!(s[usize::from(bear.slot)].status & status::TAPPED, 0);
    assert_ne!(s[usize::from(elf.slot)].status & status::TAPPED, 0);
    assert_eq!(s[spell as usize].zone, zone::stack(4));
}

/// CR 118.3, 400.3, 406.2, 601.2a, 601.2g, 601.2h: battlefield, hand, and
/// graveyard move costs refuse when unpayable (including self-exclusion) and
/// move the chosen object to owner's hand or exile.
#[test]
fn required_move_costs_list_and_pay() {
    let cases = [
        (BOUNCE_SPELL, false, 0u8, 1u8, BASIC, false, zone::hand(1)),
        (EXILE_PERM, false, 0, 0, BEAR, true, zone::exile(4)),
        (EXILE_HAND, false, 1, 0, LIFE_SPELL, true, zone::exile(4)),
        (EXILE_YARD, true, 2, 0, BEAR, true, zone::exile(4)),
        (RETURN_YARD, false, 2, 0, BEAR, true, zone::hand(0)),
    ];
    for (spell_card, from_yard, loc, owner, fodder_card, need_land, want_zone) in cases {
        let mut w = World::with_opts(20, true);
        let spell = if from_yard {
            w.grave(0, 0, spell_card)
        } else {
            w.hand(0, 0, spell_card)
        };
        if need_land {
            w.board_perm(0, BASIC, false);
        }
        assert!(w.casts(0).is_empty());
        let fodder = match loc {
            0 => u32::from(w.board_perm(owner, fodder_card, false).slot),
            1 => w.hand(0, 1, fodder_card),
            _ => w.grave(0, 1, fodder_card),
        };
        let d = w.main1();
        let d = w.choose(
            &d,
            if from_yard {
                flash_code(spell)
            } else {
                hand_code(spell)
            },
        );
        assert_eq!(w.codes(&d), [pick_code(fodder as u16)]);
        let d = w.choose(&d, pick_code(fodder as u16));
        assert_eq!(d.kind, DecisionKind::Priority);
        assert_eq!(w.g.slots[fodder as usize].zone, want_zone);
        assert_eq!(w.g.slots[spell as usize].zone, zone::stack(4));
    }
}
