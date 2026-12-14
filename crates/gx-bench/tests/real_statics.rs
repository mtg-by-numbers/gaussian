//! Static abilities from card text, proved on real cards (w7-static, CR
//! 604): each card is chosen by its shape (never by name), lowered,
//! compiled into static rows and read through the layer walk (`gx-view`
//! `ce` and `chars`) under the armed checking allocator (zero
//! allocations). Prints counts only. Skips, saying so, when the release is
//! absent.
//!
//! - an anthem for the creatures its controller controls (CR 604.1, 604.2,
//!   611.3a, 613.4c): its controller's creatures gain, an opponent's do
//!   not, and its source only when its text does not say "other";
//! - an Aura's bonus on the enchanted creature (CR 303.4m), gone when the
//!   Aura leaves (CR 604.1: it functions only on the battlefield);
//! - an Equipment's bonus following it to a new creature (CR 301.5f);
//! - a keyword grant (layer 6, CR 613.1f) that changes a combat result: an
//!   attacker given flying is no longer blocked by a ground creature
//!   (702.9b).
//!
//! An Aura's enchant ability and an Equipment's equip ability lower
//! (`gx-compile::mech`) and the lowering also accepts a layer-2 control
//! change on the attached object (CR 613.1b), but this test lowers only the
//! static abilities of the real card's text and attaches the card by an
//! `Attach` event, as an effect would attach it (CR 701.3a).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::{Row, types};
use gx_compile::statics::{Op, Rel, Scope};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::filter::CardType;
use gx_front::ir::statics::Scope as IrScope;
use gx_front::json::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram::{self, FaceRec};
use gx_state::event::{Event, EventKind};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars::{self, kw};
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
    /// Attaches `a` to `host` (CR 701.3a).
    fn attach(&mut self, a: Ref, host: Ref) {
        self.with(|cx| {
            let ev = Event::new(EventKind::Attach, 0)
                .with_a(a.to_u32())
                .with_b(host.to_u32());
            cx.emit(&ev).unwrap();
        });
    }
    /// Moves `o` to its owner's graveyard.
    fn bury(&mut self, o: Ref) {
        let gy = zone::graveyard(usize::from(self.g.slots[usize::from(o.slot)].owner()));
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    /// Power, toughness and keywords of `o` after the layer walk.
    fn chars(&mut self, o: Ref) -> (i16, i16, u64) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(o.slot);
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
                chars::get(&v, s).map_or(0, |e| chars::keywords(&e)),
            )
        })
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

/// The one static of a compiled card whose every other ability is a keyword.
fn only_static(l: &Lowered, r: &Row) -> bool {
    r.statics.len() == 1
        && l.card
            .abilities
            .iter()
            .all(|a| matches!(a, Ability::Keyword(_) | Ability::Static(_)))
}

/// "Creatures you control" (optionally "other").
fn yours(s: &Scope, other: bool) -> bool {
    s.types_any == types::CREATURE
        && s.ctl == Rel::You
        && s.other == other
        && !s.self_only
        && !s.attached
}

/// The pinned card whose one static pumps the creatures its controller
/// controls, "other" or not; its total pump (power, toughness).
fn lord<'a>(pool: &'a [Lowered], id: &str, other: bool) -> (&'a Lowered, (i16, i16)) {
    let l = by_id(pool, id);
    let r = compiled(l).unwrap_or_else(|| panic!("pinned lord {id} compiles"));
    assert!(only_static(l, &r), "pinned lord {id} static shape");
    let mut pump = (0, 0);
    for p in &r.statics[0].parts {
        match p.op {
            Op::ModPt { p: dp, t: dt } if yours(&p.scope, other) => {
                pump = (pump.0 + dp, pump.1 + dt);
            }
            _ => panic!("pinned lord {id} op"),
        }
    }
    assert!(pump.0 > 0 && pump.1 >= 0, "pinned lord {id} positive pump");
    (l, pump)
}

/// Whether `a` is a `Static` ability (through any presentation wrapper).
fn is_static(mut a: &Value) -> bool {
    while a.get("kind").and_then(Value::str) == Some("WithPresentation") {
        a = a
            .get("args")
            .and_then(|x| x.get("ability"))
            .unwrap_or(&Value::Null);
    }
    a.get("kind").and_then(Value::str) == Some("Static")
}

/// The pinned Aura or Equipment face `id` (subtype `sub`) whose every static
/// lowers through `judge`, leaving one static that pumps the object it is
/// attached to (its non-static abilities are stripped so the test exercises
/// attachment via an `Attach` event).
fn attachment(
    dir: &std::path::Path,
    id: &str,
    sub: &str,
    ty: CardType,
) -> Option<(Lowered, (i16, i16))> {
    let rel = ogram::Release::open(dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut found = None;
    rel.faces(|f, _| {
        if found.is_some()
            || f.oracle_id != id
            || !f.pool
            || f.layout != "normal"
            || f.status != "unique"
        {
            return;
        }
        let ch = f.card.get("characteristics");
        let subs = ch.and_then(|c| c.get("subtypes")).and_then(|s| s.arr());
        if !subs.is_some_and(|s| s.iter().any(|x| x.str() == Some(sub))) {
            return;
        }
        let abilities = f.card.get("abilities").and_then(|a| a.arr()).unwrap_or(&[]);
        let static_nodes: Vec<Value> = abilities.iter().filter(|a| is_static(a)).cloned().collect();
        if static_nodes.is_empty() {
            return;
        }
        let Some(obj) = f.card.obj() else {
            return;
        };
        let card = Value::Obj(
            obj.iter()
                .map(|(k, v)| {
                    let v = if k == "abilities" {
                        Value::Arr(static_nodes.clone())
                    } else {
                        v.clone()
                    };
                    (k.clone(), v)
                })
                .collect(),
        );
        let g = FaceRec {
            oracle_id: f.oracle_id.clone(),
            face_index: f.face_index,
            layout: f.layout.clone(),
            pool: f.pool,
            status: f.status.clone(),
            readings: f.readings,
            card,
            printed_pt: f.printed_pt.clone(),
            meld: None,
            name: String::new(),
        };
        let Ok(l) = lower::judge(&schema, &g) else {
            return;
        };
        if !l.card.is(ty) {
            return;
        }
        let [Ability::Static(s)] = l.card.abilities.as_slice() else {
            return;
        };
        if s.scope != IrScope::Attached {
            return;
        }
        let Some(r) = compiled(&l) else {
            return;
        };
        let mut pump = (0, 0);
        for p in &r.statics[0].parts {
            match p.op {
                Op::ModPt { p: dp, t: dt } if p.scope.attached => {
                    pump = (pump.0 + dp, pump.1 + dt);
                }
                _ => return,
            }
        }
        if pump.0 > 0 && pump.1 >= 0 {
            found = Some((l, pump));
        }
    })
    .expect("the faces decode");
    found
}

fn base(l: &Lowered) -> (i16, i16) {
    l.card.pt.expect("a creature")
}

fn add(a: (i16, i16), b: (i16, i16)) -> (i16, i16) {
    (a.0 + b.0, a.1 + b.1)
}

/// CR 604.1, 604.2, 611.3a, 613.4c: a lord without "other" pumps itself
/// and its controller's other creatures; one with "other" pumps only the
/// others; neither pumps an opponent's creature.
#[test]
fn an_anthem_pumps_its_controllers_creatures_only() {
    let Some((_, pool)) = pool() else {
        println!("real_statics: SKIP: {}", ogram::ABSENT);
        return;
    };
    const LORDS: &[(bool, &str)] = &[
        (false, "3754dce0-3e97-406f-8807-a4942a222c41"),
        (true, "21e9e1a9-5d6d-473e-adab-6a1e8e2b0ebd"),
    ];
    let plain = vanilla(&pool);
    for &(other, id) in LORDS {
        let (lord, pump) = lord(&pool, id, other);
        let book = RealBook::of(&[lord, plain]).expect("the cards compile");
        let mut w = W::new(book);
        let armed = gx_alloc::check::arm();
        let a = w.active();
        let opp = (a + 1) % 4;
        let src = w.create(1, a);
        let mine = w.create(2, a);
        let theirs = w.create(2, opp);
        let got = (w.chars(src), w.chars(mine), w.chars(theirs));
        assert_eq!(armed.disarm(), 0);
        // The source is in its own scope only as a creature, and only
        // when the text does not say "other".
        if lord.card.is(CardType::Creature) {
            let me = if other {
                base(lord)
            } else {
                add(base(lord), pump)
            };
            assert_eq!((got.0.0, got.0.1), me, "the source (other={other})");
        }
        println!(
            "real_statics: lord other={other} creature={}",
            lord.card.is(CardType::Creature)
        );
        assert_eq!(
            (got.1.0, got.1.1),
            add(base(plain), pump),
            "its controller's creature"
        );
        assert_eq!((got.2.0, got.2.1), base(plain), "an opponent's creature");
    }
    println!("real_statics: lords proved {}", LORDS.len());
}

/// CR 303.4m, 604.1: an Aura's static pumps the enchanted creature and
/// no other; when the Aura leaves the battlefield the bonus is gone.
#[test]
fn an_auras_bonus_is_on_the_enchanted_creature_until_it_leaves() {
    let Some((dir, pool)) = pool() else {
        println!("real_statics: SKIP: {}", ogram::ABSENT);
        return;
    };
    const AURA: &str = "00cb93a8-5d33-4c6a-9e2a-4b3560f76f3f";
    let (aura, pump) =
        attachment(&dir, AURA, "Aura", CardType::Enchantment).expect("pinned Aura compiles");
    let plain = vanilla(&pool);
    let book = RealBook::of(&[&aura, plain]).expect("the cards compile");
    let mut w = W::new(book);
    let armed = gx_alloc::check::arm();
    let a = w.active();
    let host = w.create(2, a);
    let bystander = w.create(2, a);
    let au = w.create(1, a);
    w.attach(au, host);
    let on = (w.chars(host), w.chars(bystander));
    w.bury(au);
    let off = w.chars(host);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        (on.0.0, on.0.1),
        add(base(plain), pump),
        "the enchanted creature"
    );
    assert_eq!((on.1.0, on.1.1), base(plain), "another creature");
    assert_eq!((off.0, off.1), base(plain), "the Aura has left");
}

/// CR 301.5f: an Equipment's bonus is on the creature it is attached to,
/// and follows it when it is attached to another.
#[test]
fn an_equipments_bonus_follows_it_to_a_new_creature() {
    let Some((dir, pool)) = pool() else {
        println!("real_statics: SKIP: {}", ogram::ABSENT);
        return;
    };
    const EQ: &str = "01ab7724-1967-4da6-aebd-3729983d6a0e";
    let (eq, pump) =
        attachment(&dir, EQ, "Equipment", CardType::Artifact).expect("pinned Equipment compiles");
    let plain = vanilla(&pool);
    let book = RealBook::of(&[&eq, plain]).expect("the cards compile");
    let mut w = W::new(book);
    let armed = gx_alloc::check::arm();
    let a = w.active();
    let first = w.create(2, a);
    let second = w.create(2, a);
    let e = w.create(1, a);
    w.attach(e, first);
    let before = (w.chars(first), w.chars(second));
    w.attach(e, second);
    let after = (w.chars(first), w.chars(second));
    assert_eq!(armed.disarm(), 0);
    let up = add(base(plain), pump);
    assert_eq!(
        ((before.0.0, before.0.1), (before.1.0, before.1.1)),
        (up, base(plain))
    );
    assert_eq!(
        ((after.0.0, after.0.1), (after.1.0, after.1.1)),
        (base(plain), up)
    );
}

/// CR 613.1f, 702.9b: a static that gives its controller's creatures
/// flying turns a blockable attacker into one a ground creature cannot
/// block.
#[test]
fn a_keyword_grant_changes_who_can_block() {
    let Some((_, pool)) = pool() else {
        println!("real_statics: SKIP: {}", ogram::ABSENT);
        return;
    };
    const GRANTER: &str = "94b703c4-5584-4913-8365-7e9f2f535c2d";
    let granter = by_id(&pool, GRANTER);
    assert!(
        compiled(granter).is_some_and(|r| {
            only_static(granter, &r)
                && r.statics[0].parts.iter().all(|p| match p.op {
                    Op::AddKeywords(k) => {
                        k == kw::FLYING
                            && p.scope.ctl == Rel::You
                            && !p.scope.self_only
                            && !p.scope.attached
                            && p.scope.types_any & types::CREATURE != 0
                    }
                    _ => false,
                })
                && r.statics[0]
                    .parts
                    .iter()
                    .any(|p| p.op == Op::AddKeywords(kw::FLYING))
        }),
        "pinned flying granter {GRANTER} compiles"
    );
    let plain = vanilla(&pool);
    // Blocks offered to the defender's ground creature, with and without
    // the granting permanent on the attacker's side.
    let blocks = |with: bool| {
        let book = RealBook::of(&[granter, plain]).expect("the cards compile");
        let mut w = W::new(book);
        let a = w.active();
        let def = (a + 1) % 4;
        if with {
            w.create(1, a);
        }
        let att = w.create(2, a);
        let _ground = w.create(2, def);
        let armed = gx_alloc::check::arm();
        let flying = w.chars(att).2 & kw::FLYING != 0;
        let o = w.step();
        let o = w.until(o, |_, d| d.kind == DecisionKind::DeclareAttackers);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let want = (u32::from(att.slot) << 12) | u32::from(def);
        let at = w
            .entry(&d, |c| {
                class_of(c) == class::ATTACK && c & 0xFF_FFFF == want
            })
            .expect("the attack is offered");
        let o = w.apply(&d, at);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let o = w.apply(&d, d.count - 1);
        // A seat with no legal block is asked nothing (CR 509.1a): the
        // unblocked attacker then deals its combat damage (510.1).
        let o = w.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers || w.g.seats[usize::from(def)].life < 20
        });
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let n = if d.kind == DecisionKind::DeclareBlockers {
            (0..d.count)
                .filter(|&i| class_of(w.code(&d, i)) == class::BLOCK)
                .count()
        } else {
            0
        };
        assert_eq!(armed.disarm(), 0);
        (flying, n, 20 - w.g.seats[usize::from(def)].life)
    };
    let power = i32::from(base(plain).0);
    assert_eq!(
        blocks(false),
        (false, 1, 0),
        "a ground attacker can be blocked"
    );
    assert_eq!(blocks(true), (true, 0, power), "the granted flier cannot");
}

/// A synthetic row holding `n` statics of one pump part each.
fn row_with(n: usize, p: i16) -> Row {
    let part = gx_compile::statics::PartRow {
        ext: 0,
        op: Op::ModPt { p, t: p },
        scope: Scope::default(),
    };
    Row {
        statics: (0..n)
            .map(|_| gx_compile::statics::StaticRow {
                parts: vec![part],
                ..Default::default()
            })
            .collect(),
        ..Row::default()
    }
}

/// CR 604.1: a static of a card id past 1,023 loads, ids are dense across
/// the book, and one read of the flat table gives the part. An off-by-one in
/// the offset table fails the pump values below.
#[test]
fn static_routine_ids_are_dense_and_the_part_table_is_flat() {
    use gx_bench::real::statics::{BASE, END, Statics};
    let mut rows = vec![Row::default(); 1_499];
    rows.push(row_with(1, 3));
    rows.push(Row::default());
    rows.push(row_with(2, 5));
    let s = Statics::of(&rows).expect("a card id past 1,023 loads");
    let a = s.of_card(1_500);
    assert_eq!(a.len(), 1);
    assert!((BASE..END).contains(&a[0].routine));
    assert_eq!(a[0].routine, BASE);
    assert!(s.of_card(1_501).is_empty());
    let b = s.of_card(1_502);
    assert_eq!((b[0].routine, b[1].routine), (BASE + 1, BASE + 2));
    let p = s.part(a[0].routine, 0).expect("part 0");
    assert_eq!((p.p, p.t), (3, 3));
    assert!(s.part(a[0].routine, 1).is_none());
    assert_eq!(s.part(b[1].routine, 0).map(|p| p.p), Some(5));
    assert!(s.part(b[1].routine + 1, 0).is_none());
    assert!(s.part(BASE - 1, 0).is_none());
}
