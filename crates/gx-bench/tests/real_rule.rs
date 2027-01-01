//! Rule-changing statics from card text, proved on real cards (w11-rule, CR
//! 613.11, 508.1c, 509.1b): each card is chosen by its shape (never by
//! name), lowered, compiled into static rows and read through the layer
//! walk (`gx-view` `ce` and `chars`) and the declare frames under the armed
//! checking allocator (zero allocations). Prints counts only. Skips, saying
//! so, when the release is absent.
//!
//! - a creature that can't block is never a block candidate while another
//!   creature of its seat is (CR 509.1);
//! - an attacker that can't be blocked is blocked by nothing (CR 509.1b);
//! - an effect that makes a rule change compiles to a rules-layer part and
//!   gives the program the rule fact (`Program::has_rules`);
//! - the compile's rule bits are the view's, shifted (the two lists agree).
//!
//! No pool card has a static "can't attack" of this shape (its text has a
//! condition or an exception), so that rule is proved on the hand-built
//! program in `gx-core`'s `w11_rule` test.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::Row;
use gx_compile::rule::{CANT_ATTACK, CANT_BE_BLOCKED, CANT_BLOCK, CANT_UNTAP, MUST_ATTACK};
use gx_compile::statics::Op;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    next: u16,
}

impl W {
    /// A four-seat game at its first priority decision; every library
    /// cycles the program's card ids.
    fn new(book: RealBook) -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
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
    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }
    /// Legal code `i` of decision `d`.
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    /// The first legal entry of `d` whose code passes `f`.
    fn entry(&mut self, d: &Decision, f: impl Fn(u32) -> bool) -> Option<u16> {
        (0..d.count).find(|&i| f(self.code(d, i)))
    }
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }
    /// Puts card `card` onto the battlefield under `owner`, not summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> Ref {
        let slot = self.next;
        self.next += 1;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }
    /// The `chars` flags and keywords of `o` after the layer walk.
    fn chars(&mut self, o: Ref) -> (u8, u64) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let e = chars::get(&v, usize::from(o.slot)).expect("an entry");
            (e.flags, chars::keywords(&e))
        })
    }
    /// Passes (entry 0) to the first decision of `kind`.
    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }
    /// The codes of `class` at decision `d`.
    fn codes_of(&mut self, d: &Decision, c: u8) -> Vec<u32> {
        (0..d.count)
            .map(|i| self.code(d, i))
            .filter(|&x| class_of(x) == c)
            .collect()
    }
    /// Declares `o` attacking seat `t`, then DONE.
    fn declare(&mut self, o: Ref, t: u8) -> Outcome {
        let d = self.to(DecisionKind::DeclareAttackers);
        let want = ((u32::from(o.slot)) << 12) | u32::from(t);
        let i = self
            .entry(&d, |c| {
                class_of(c) == class::ATTACK && c & 0xFF_FFFF == want
            })
            .expect("the attack is offered");
        let Outcome::Decision(d) = self.apply(&d, i) else {
            panic!("a decision follows an attack")
        };
        self.apply(&d, d.count - 1)
    }
    /// Passes to the declare blockers decision, or `None` when the combat
    /// table empties with no such decision (no creature could block).
    fn blockers(&mut self, o: Outcome) -> Option<Decision> {
        let o = self.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers || w.combat_rows() == 0
        });
        match o {
            Outcome::Decision(d) if d.kind == DecisionKind::DeclareBlockers => Some(d),
            _ => None,
        }
    }
    fn combat_rows(&self) -> usize {
        u16::from_le_bytes([self.g.combat[4], self.g.combat[5]]) as usize
    }
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

/// The lowered pool and the release directory, or None (absent).
fn pool() -> Option<(std::path::PathBuf, Vec<Lowered>)> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached(&rel).expect("the faces decode");
    Some((dir, cards))
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// The pinned vanilla creature with positive toughness.
fn vanilla(pool: &[Lowered]) -> &Lowered {
    const ID: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";
    let l = by_id(pool, ID);
    assert!(
        l.card.is(CardType::Creature)
            && l.card.types.len() == 1
            && l.card.abilities.is_empty()
            && l.card.pt.is_some_and(|p| p.0 > 0 && p.1 > 0)
            && compiled(l).is_some(),
        "pinned vanilla creature {ID} compiles"
    );
    l
}

/// The pinned card whose one static has only rule parts of `bits` whose
/// scope passes `ok`.
fn rule_card<'a>(
    pool: &'a [Lowered],
    id: &str,
    creature: bool,
    bits: u16,
    ok: impl Fn(&gx_compile::statics::Scope) -> bool,
) -> &'a Lowered {
    let l = by_id(pool, id);
    assert!(
        (!creature || l.card.is(CardType::Creature))
            && compiled(l).is_some_and(|r| {
                r.statics.len() == 1
                    && r.statics[0]
                        .parts
                        .iter()
                        .all(|p| p.op == Op::Rule(bits) && ok(&p.scope))
            }),
        "pinned rule card {id} compiles with expected shape"
    );
    l
}

/// The rule bits the compile gives are the view's, shifted down by four.
#[test]
fn the_compiles_rule_bits_are_the_views() {
    let s = ch_flag::RULE_SHIFT;
    assert_eq!(CANT_ATTACK, u16::from(ch_flag::CANT_ATTACK) >> s);
    assert_eq!(CANT_BLOCK, u16::from(ch_flag::CANT_BLOCK) >> s);
    assert_eq!(CANT_BE_BLOCKED, u16::from(ch_flag::CANT_BE_BLOCKED) >> s);
    assert_eq!(MUST_ATTACK, u16::from(ch_flag::MUST_ATTACK) >> s);
    let spare = ch_flag::RULE_SPARE_SHIFT;
    assert_eq!(CANT_UNTAP >> spare, u16::from(ch_flag::spare::CANT_UNTAP));
    use gx_compile::rule::{BE_BLOCKED, BLOCKED_BY_ALL, IGNORE_DEFENDER, TOUGHNESS_DAMAGE};
    assert_eq!(
        BLOCKED_BY_ALL >> spare,
        u16::from(ch_flag::spare::BLOCKED_BY_ALL)
    );
    assert_eq!(BE_BLOCKED >> spare, u16::from(ch_flag::spare::BE_BLOCKED));
    assert_eq!(
        IGNORE_DEFENDER >> spare,
        u16::from(ch_flag::spare::IGNORE_DEFENDER)
    );
    assert_eq!(
        TOUGHNESS_DAMAGE >> spare,
        u16::from(ch_flag::spare::TOUGHNESS_DAMAGE)
    );
    assert_eq!(
        gx_compile::rule::CANT_ACTIVATE >> spare,
        u16::from(ch_flag::spare::CANT_ACTIVATE)
    );
    assert_eq!(
        gx_compile::rule::CANT_MAKE_MANA >> spare,
        u16::from(ch_flag::spare::CANT_MAKE_MANA)
    );
    assert_eq!(gx_compile::rule::LIVE_SEAT, ch_flag::RULE_LIVE_SEAT);
    assert_eq!(gx_compile::rule::LIVE_EXCLUDE, ch_flag::RULE_LIVE_EXCLUDE);
}

/// CR 508.1d, 613.11: a printed "attacks each combat if able" static compiles
/// to a rule part with `MUST_ATTACK` and `p == 0` (not a goad, which uses
/// `p == 1`) and sets `Program::has_rules`.
#[test]
fn a_must_attack_static_part_writes_p_zero() {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::card::Card;
    use gx_front::ir::change::Change;
    use gx_front::ir::rule::Rule;
    use gx_front::ir::statics::{Scope, StaticAbility};
    let card = Card {
        types: vec![CardType::Artifact, CardType::Creature],
        pt: Some((5, 3)),
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Rule(Box::new(Rule::MustAttack))],
            cond: None,
        })],
        ..Card::default()
    };
    let l = Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    };
    let book = RealBook::of(&[&l]).expect("the card compiles");
    assert!(book.has_rules());
    let statics = book.statics(1, 0);
    assert_eq!(statics.len(), 1);
    let part = book.part(statics[0].routine, 0).expect("rule part");
    assert_eq!(part.op, gx_view::ce::part::Op::Rule);
    assert_eq!(part.arg, u64::from(MUST_ATTACK));
    assert_eq!(part.p, 0, "printed attack requirement must write p == 0");
    assert!(part.filter.self_only);
}

/// CR 509.1b, 613.11: a creature that can't block is never a block
/// candidate while another creature of the same seat is, and the rule bit is
/// its own.
#[test]
fn a_real_creature_that_cant_block_is_never_a_block_candidate() {
    let Some((_, pool)) = pool() else {
        println!("real_rule: SKIP: {}", ogram::ABSENT);
        return;
    };
    const WALL: &str = "04936918-7ef3-42fa-b0cd-87d18cb69d2c";
    let me = |s: &gx_compile::statics::Scope| s.self_only;
    let wall = rule_card(&pool, WALL, true, CANT_BLOCK, me);
    let plain = vanilla(&pool);
    let book = RealBook::of(&[wall, plain]).expect("the cards compile");
    assert!(book.has_rules());
    let mut w = W::new(book);
    let a = w.active();
    let def = (a + 1) % 4;
    let atk = w.create(2, a);
    let bad = w.create(1, def);
    let good = w.create(2, def);
    let armed = gx_alloc::check::arm();
    let flags = (w.chars(bad).0, w.chars(good).0);
    let o = w.declare(atk, def);
    let d = w.blockers(o).expect("the vanilla defender may block");
    assert_eq!(armed.disarm(), 0);
    let codes = w.codes_of(&d, class::BLOCK);
    assert_ne!(flags.0 & ch_flag::CANT_BLOCK, 0);
    assert_eq!(flags.1 & ch_flag::CANT_BLOCK, 0);
    let by = |o: Ref| {
        codes
            .iter()
            .filter(|&&c| (c & 0xFF_FFFF) >> 12 == u32::from(o.slot))
            .count()
    };
    assert_eq!(by(bad), 0, "the creature that can't block");
    assert!(by(good) > 0, "the other defender");
    println!("real_rule: cant-block creature proved");
}

/// CR 611.2a, 613.11: an ability whose effect makes a rule change ("target
/// creature can't be blocked this turn") compiles it to a rules-layer part
/// of its effect table, and the program has the rule fact. The effect's
/// text lowers only once the front end accepts a live evaluation of a
/// one-object set (not built), so the card is an invented one.
#[test]
fn an_effect_with_a_rule_change_gives_the_program_the_rule_fact() {
    use gx_front::ir::ability::{Ability, Limits};
    use gx_front::ir::card::Card;
    use gx_front::ir::change::Change;
    use gx_front::ir::continuous::Continuous;
    use gx_front::ir::cost::{Cost, CostPart};
    use gx_front::ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
    use gx_front::ir::filter::{Filter, Zone};
    use gx_front::ir::rule::Rule;
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Any,
                    players: Players::All,
                }],
                effects: vec![Effect::Continuous(Continuous {
                    duration: gx_front::ir::continuous::Duration::EndOfTurn,
                    changes: vec![Change::Rule(Box::new(Rule::CantBeBlocked))],
                    on: Recipient::Target(0),
                })],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let l = Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    };
    let row = compiled(&l).expect("the card compiles");
    let part = &row.effects.abilities[0][0][0];
    assert_eq!(part.op, Op::Rule(CANT_BE_BLOCKED));
    let book = RealBook::of(&[&l]).expect("the card compiles");
    assert!(book.has_rules());
}

/// CR 509.1b, 613.11: an attacker that can't be blocked is blocked by
/// nothing; the same attacker without the rule would be offered blockers.
#[test]
fn a_real_unblockable_attacker_is_never_blocked() {
    let Some((_, pool)) = pool() else {
        println!("real_rule: SKIP: {}", ogram::ABSENT);
        return;
    };
    const SNEAK: &str = "104a8f76-d178-4a33-bb59-e8767da3d982";
    let me = |s: &gx_compile::statics::Scope| s.self_only;
    let sneak = rule_card(&pool, SNEAK, true, CANT_BE_BLOCKED, me);
    let plain = vanilla(&pool);
    let book = RealBook::of(&[sneak, plain]).expect("the cards compile");
    let mut w = W::new(book);
    let a = w.active();
    let atk = w.create(1, a);
    let def = (a + 1) % 4;
    w.create(2, def);
    let armed = gx_alloc::check::arm();
    let o = w.declare(atk, def);
    let none = w.blockers(o).is_none();
    assert_eq!(armed.disarm(), 0);
    assert!(none);
    println!("real_rule: cant-be-blocked static proved");
}

/// CR 701.15a, 701.15b: a goad an effect makes compiles to a rule part with
/// `MUST_ATTACK` and `p == GOAD`, the marker the attack check reads to name
/// the goader (an effect's record holds its controller).
#[test]
fn a_goad_effect_part_writes_the_goad_marker() {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::card::Card;
    use gx_front::ir::change::Change;
    use gx_front::ir::continuous::{Continuous, Duration};
    use gx_front::ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
    use gx_front::ir::filter::{Filter, Zone};
    use gx_front::ir::rule::Rule;
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: Duration::UntilYourNextTurn,
                changes: vec![Change::Rule(Box::new(Rule::Goad))],
                on: Recipient::Target(0),
            })],
            ..Default::default()
        })],
        ..Card::default()
    };
    let l = Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    };
    let book = RealBook::of(&[&l]).expect("the card compiles");
    let part = book.part(1, 0).expect("the effect's rule part");
    assert_eq!(part.op, gx_view::ce::part::Op::Rule);
    assert_eq!(part.arg, u64::from(MUST_ATTACK));
    assert_eq!(part.p, gx_core::control::combat::require::GOAD);
}

/// CR 701.54a, 701.54c: an effect that tempts compiles to the Ring-bearer's
/// two parts (legendary, then the rules mark), each carrying the Ring-bearer
/// marker the replacement and the block check read, and gives the program the
/// rule fact, so the block check does not return early (`Program::has_rules`).
#[test]
fn a_ring_tempt_writes_the_bearer_parts_and_the_rule_fact() {
    use gx_front::ir::ability::{Ability, TriggerEvent};
    use gx_front::ir::card::Card;
    use gx_front::ir::effect::{Body, Effect, KeywordAct};
    use gx_front::ir::filter::{PlayerRef, Zone};
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: gx_front::ir::filter::Filter::Any,
            },
            body: Body {
                effects: vec![Effect::KeywordAct(Box::new(KeywordAct::RingTempts(
                    PlayerRef::You,
                )))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let l = Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    };
    let book = RealBook::of(&[&l]).expect("the card compiles");
    assert!(book.has_rules(), "the Ring's rules part counts as a rule");
    let routine = gx_bench::real::TRIGGERS + 8;
    let marker = gx_core::control::combat::require::RING_BEARER;
    let types = book.part(routine, 0).expect("the legendary part");
    assert_eq!(types.op, gx_view::ce::part::Op::AddTypes);
    assert_eq!(types.p, marker);
    assert_eq!(types.arg, u64::from(gx_view::sba_cand::ty::LEGENDARY) << 16);
    let rule = book.part(routine, 1).expect("the rules part");
    assert_eq!((rule.op, rule.p), (gx_view::ce::part::Op::Rule, marker));
}
