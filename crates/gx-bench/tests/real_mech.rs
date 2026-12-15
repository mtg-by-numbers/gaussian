//! Keyword mechanics lowered from card text (w7-mech), proved on real
//! cards chosen by shape (never by name), under the armed checking
//! allocator (zero allocations in engine code). Prints counts only. Skips,
//! saying so, when the release is absent.
//!
//! - Landwalk (CR 702.14c): a real swampwalker can't be blocked while the
//!   defending player controls a real Swamp, and can be while it controls
//!   only an Island.
//! - Protection from a colour (702.16b, 702.16f): a real protection
//!   creature is not a legal target of a real spell of that colour (it is
//!   of another colour's), and a real creature of that colour is not
//!   offered as its blocker.
//! - Enchant and equip (702.5a, 303.4a, 702.6a): a real Aura's and a real
//!   Equipment's own keyword node is lowered with the face's real
//!   characteristics and the compiled row is checked: the Aura face, its
//!   enchant restriction and spell target; the equip ability's cost,
//!   sorcery timing, "creature you control" target and `ATTACH_TO`. Whole
//!   real Auras and Equipment are cast, attached and equipped through the
//!   engine in `tests/real_attached.rs`.
//!
//! The program is `RealBook` itself: it serves the face bytes and the
//! basic land types' subtype ids.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::{Row, compile, types};
use gx_compile::mech::attach;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::filter::CardType;
use gx_front::ir::keyword::Keyword;
use gx_front::json::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram::{self, FaceRec};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    p: RealBook,
    next: u16,
}

impl W {
    /// A four-seat game of land decks at its first priority decision.
    fn new(p: RealBook, land: u16) -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            p,
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        let deck = [land; 12];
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
        w.until(o, |d| d.kind == DecisionKind::Priority);
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.p, &mut *self.x);
        let mut log = ();
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.p, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.p, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn until(&mut self, mut o: Outcome, stop: impl Fn(&Decision) -> bool) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { return o };
            if stop(&d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(d.frame).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }
    /// Puts `card` onto the battlefield under `owner`, not summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }
    /// Attacks seat `t` with `o`, then returns the blocking seat's codes;
    /// empty when no block is legal (no decision is posed, and the attack
    /// deals its damage).
    fn blocks_against(&mut self, o: ObjRef, t: u8) -> Vec<u32> {
        let s = self.step();
        let Outcome::Decision(d) = self.until(s, |d| d.kind == DecisionKind::DeclareAttackers)
        else {
            panic!("no attack")
        };
        let want = self
            .codes(&d)
            .iter()
            .position(|&c| {
                class_of(c) == class::ATTACK
                    && c & 0xFF_FFFF == u32::from(o.slot) << 12 | u32::from(t)
            })
            .expect("attack offered");
        let Outcome::Decision(d) = self.apply(&d, want as u16) else {
            panic!("after attack")
        };
        let done = self.codes(&d).len() - 1;
        let o = self.apply(&d, done as u16);
        let armed = gx_alloc::check::arm();
        let life = |w: &W| w.g.seats[usize::from(t)].life;
        let mut o = o;
        for _ in 0..200 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::DeclareBlockers {
                assert_eq!(armed.disarm(), 0);
                return self.codes(&d);
            }
            if life(self) < 20 {
                assert_eq!(armed.disarm(), 0);
                return Vec::new();
            }
            o = self.apply(&d, 0);
        }
        panic!("combat never ended")
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_mech: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

/// The real-card program of `cards`: it serves the face bytes (attachment
/// kind, enchant, protection, landwalk) and the basic land types' subtype
/// ids itself.
fn book(cards: &[&Lowered]) -> RealBook {
    RealBook::of(cards).expect("the cards compile")
}

fn row(l: &Lowered) -> Option<Row> {
    compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// A pinned creature whose only ability is `k` (and none for `None`).
fn only<'a>(
    pool: &'a [Lowered],
    id: &str,
    k: impl Fn(&Keyword) -> bool,
    colours: Option<u8>,
) -> &'a Lowered {
    let l = by_id(pool, id);
    assert!(
        l.card.is(CardType::Creature)
            && l.card.types.len() == 1
            && match l.card.abilities.as_slice() {
                [] => colours.is_some(),
                [Ability::Keyword(x)] => k(x),
                _ => false,
            }
            && row(l).is_some_and(|r| colours.is_none_or(|c| r.colours == c)),
        "pinned creature {id} compiles with expected shape"
    );
    l
}

/// The basic land of a type (CR 305.6).
fn basic<'a>(pool: &'a [Lowered], name: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes == [name]
                && row(l).is_some()
        })
        .expect("a basic land")
}

/// CR 702.14c: landwalk against the defending player's lands.
#[test]
fn a_real_swampwalker_is_unblockable_only_while_the_defender_has_a_swamp() {
    const WALKER: &str = "1c68e877-ee47-42bf-a867-3f7f479eae1c";
    const BEAR: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";
    let Some(pool) = pool() else { return };
    let walker = only(&pool, WALKER, |k| *k == Keyword::Landwalk(1 << 2), None);
    let bear = only(&pool, BEAR, |_| false, Some(1 << 4));
    let swamp = basic(&pool, "Swamp");
    let island = basic(&pool, "Island");
    // Ids: 1 walker, 2 bear, 3 swamp, 4 island.
    for (land, offered) in [(3u16, false), (4u16, true)] {
        let mut w = W::new(book(&[walker, bear, swamp, island]), 4);
        assert!(w.p.has_landwalk());
        let a = w.active();
        let def = u8::from(a == 0);
        let wk = w.create(1, a);
        let b = w.create(2, def);
        w.create(land, def);
        let codes = w.blocks_against(wk, def);
        let blocks = codes
            .iter()
            .filter(|&&c| class_of(c) == class::BLOCK && (c & 0xFF_FFFF) >> 12 == u32::from(b.slot))
            .count();
        assert_eq!(blocks > 0, offered, "land id {land}: {codes:x?}");
    }
    println!("real_mech: landwalk checked against a swamp and an island");
}

/// CR 702.16b, 702.16f: protection from a colour against a spell's target
/// and a blocker of that colour.
#[test]
fn a_real_protection_creature_is_not_targeted_or_blocked_by_its_colour() {
    const PROT: &str = "01d70534-7c26-4a54-9eca-d0ebbefc2159";
    const FOE: &str = "008290c2-499d-425b-9a6c-c4aeb47c33ff";
    const BAD: &str = "0040db73-ac11-4c15-a1ac-5a2c4c085f09";
    const GOOD: &str = "0bdebad7-a05e-439a-b5a9-241a2d09f943";
    let Some(pool) = pool() else { return };
    // A pinned spell of a colour whose one target is "target creature".
    let spell = |id: &str, col: Option<u8>| {
        let l = by_id(&pool, id);
        let creature = l.card.abilities.iter().any(|a| match a {
            Ability::Spell(b) => {
                b.targets.len() == 1
                    && b.targets[0].filter == gx_front::ir::filter::Filter::Type(CardType::Creature)
            }
            _ => false,
        });
        let r = row(l).expect("pinned spell compiles");
        assert!(
            creature && r.targets.len() == 1 && col.is_none_or(|c| r.colours == c),
            "pinned spell {id} shape"
        );
        (l, r.colours)
    };
    let prot = by_id(&pool, PROT);
    let [Ability::Keyword(Keyword::Protection(c))] = prot.card.abilities.as_slice() else {
        panic!("pinned protection creature {PROT} shape");
    };
    let c = *c;
    assert!(
        prot.card.is(CardType::Creature) && c.count_ones() == 1 && row(prot).is_some(),
        "pinned protection creature {PROT} compiles"
    );
    let foe = only(&pool, FOE, |_| false, Some(c));
    let (bad, _) = spell(BAD, Some(c));
    let (good, other) = spell(GOOD, None);
    assert_ne!(other, c, "good spell has another colour");
    let island = basic(&pool, "Island");
    // Ids: 1 protected, 2 foe, 3 bad spell, 4 good spell, 5 island.
    let mut w = W::new(book(&[prot, foe, bad, good, island]), 5);
    let a = w.active();
    let def = u8::from(a == 0);
    let p = w.create(1, a);
    let f = w.create(2, def);
    let spec_of = |w: &W, id: u16| w.p.row(id).unwrap().targets[0];
    let (sb, sg) = (spec_of(&w, 3), spec_of(&w, 4));
    // The spell objects themselves, so their colours are read from the real
    // faces (`RealBook::face`) by `source_colours`, not passed as raw masks.
    let (bo, go) = (w.create(3, a), w.create(4, a));
    let armed = gx_alloc::check::arm();
    let (no, yes) = w.with(|cx| {
        let mut t = |s, o: gx_state::store::ObjRef| {
            let col = gx_core::target::source_colours(cx, o.to_u32()).unwrap();
            let ok = gx_core::target::legal(cx, &s, p.to_u32(), (def, 0), col).unwrap();
            (col, ok)
        };
        (t(sb, bo), t(sg, go))
    });
    assert_eq!(no.0, c, "the bad spell reads the protection colour");
    assert_eq!(yes.0, other, "the good spell reads its own colour");
    let (no, yes) = (no.1, yes.1);
    assert_eq!(armed.disarm(), 0);
    assert!(!no, "a spell of its protection colour targets it");
    assert!(yes, "a spell of another colour may");
    // Its controller attacks; the foe of that colour is not offered.
    let codes = w.blocks_against(p, def);
    assert!(
        !codes
            .iter()
            .any(|&c| class_of(c) == class::BLOCK && (c & 0xFF_FFFF) >> 12 == u32::from(f.slot)),
        "{codes:x?}"
    );
    println!("real_mech: protection checked against targeting and blocking");
}

/// The pinned pool face `id` with only the ability node `pick` keeps: its real
/// characteristics and the real keyword node.
fn with_only(
    dir: &std::path::Path,
    id: &str,
    pick: impl Fn(&Value) -> bool,
) -> Result<Card, lower::Refusal> {
    let rel = ogram::Release::open(dir).expect("the pinned release checks");
    let mut out = None;
    rel.faces(|f, _| {
        if out.is_some()
            || f.oracle_id != id
            || !f.pool
            || f.status != "unique"
            || f.layout != "normal"
        {
            return;
        }
        let Some(abs) = f.card.get("abilities").and_then(Value::arr) else {
            return;
        };
        let Some(node) = abs.iter().find(|a| pick(a)) else {
            return;
        };
        let Some(obj) = f.card.obj() else { return };
        let card = Value::Obj(
            obj.iter()
                .map(|(k, v)| {
                    let v = if k == "abilities" {
                        Value::Arr(vec![node.clone()])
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
            pool: true,
            status: f.status.clone(),
            readings: 1,
            card,
            printed_pt: f.printed_pt.clone(),
            meld: None,
            name: String::new(),
        };
        out = Some(lower::lower(&g));
    })
    .expect("the faces decode");
    out.unwrap_or_else(|| panic!("pinned face {id} with matching ability not found"))
}

/// CR 702.5a, 303.4a: a real Aura's enchant keyword makes an Aura face
/// with its restriction and a target of that kind.
#[test]
fn a_real_aura_compiles_to_an_aura_face_and_target() {
    const ID: &str = "0006faf6-7a61-426c-9034-579f2cfcfa83";
    let Some(dir) = ogram::default_dir() else {
        println!("real_mech: SKIP: {}", ogram::ABSENT);
        return;
    };
    let card = with_only(&dir, ID, |a| {
        a.get("kind").and_then(Value::str) == Some("Enchant")
            && a.get("args")
                .and_then(|x| x.get("hosts"))
                .and_then(|h| h.get("Permanents"))
                == Some(
                    &gx_front::json::parse(br#"{"args":"Creature","kind":"CardType"}"#).unwrap(),
                )
    })
    .expect("the pinned Aura lowers");
    let r = row(&Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    })
    .expect("the Aura compiles");
    assert_eq!(r.mech.attach, attach::AURA);
    assert_eq!(r.mech.enchant, types::CREATURE);
    assert_eq!(r.targets.len(), 1);
    assert_eq!(r.targets[0].types, types::CREATURE);
    assert_eq!(attach::AURA, gx_view::ce::part::attach::AURA);
}

/// CR 702.6a: a real Equipment's equip keyword becomes its activated
/// ability.
#[test]
fn a_real_equipment_compiles_to_its_equip_ability() {
    const ID: &str = "00573e77-8ff6-4acb-8683-8827d965288f";
    let Some(dir) = ogram::default_dir() else {
        println!("real_mech: SKIP: {}", ogram::ABSENT);
        return;
    };
    let card = with_only(&dir, ID, |a| {
        a.get("kind").and_then(Value::str) == Some("Activated")
            && a.get("args")
                .and_then(|x| x.get("origin"))
                .and_then(Value::str)
                == Some("Equip")
    })
    .expect("the pinned Equipment lowers");
    let r = row(&Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    })
    .expect("the Equipment compiles");
    assert_eq!(r.mech.attach, attach::EQUIPMENT);
    assert_eq!(attach::EQUIPMENT, gx_view::ce::part::attach::EQUIPMENT);
    let [ab] = r.abilities.as_slice() else {
        panic!("one ability")
    };
    assert!(ab.sorcery && !ab.tap && !ab.mana);
    assert_eq!(ab.targets.len(), 1);
    let t = ab.targets[0];
    assert_eq!(t.types, types::CREATURE);
    assert_ne!(t.zones & gx_prog::spell::Target::YOURS, 0);
    let attach_to = gx_compile::routine::assemble_text("ATTACH_TO ctx.self, r0\nRET").unwrap();
    assert_eq!(ab.ops, attach_to);
}

/// CR 305.6, #482: a program whose cards never name Swamp reports id 0 for
/// Swamp in `basic_land_subtypes` without minting new ids or shifting named
/// subtypes' ids.
#[test]
fn a_program_without_a_swamp_reports_zero_for_it() {
    const BEAR: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";
    let Some(pool) = pool() else { return };
    let island = basic(&pool, "Island");
    let forest = basic(&pool, "Forest");
    let bear = only(&pool, BEAR, |_| false, Some(1 << 4));
    let st = gx_compile::filter::Subtypes::default();
    let island_row = compile(&island.card, &st).expect("island compiles");
    let forest_row = compile(&forest.card, &st).expect("forest compiles");
    let bear_row = compile(&bear.card, &st).expect("bear compiles");
    let island_id = island_row.subtypes[0];
    let forest_id = forest_row.subtypes[0];
    assert_ne!(island_id, 0);
    assert_ne!(forest_id, 0);

    let p = book(&[island, forest, bear]);
    let basics = p.basic_land_subtypes();
    assert_eq!(
        basics[2], 0,
        "unnamed Swamp slot must be 0 (basics={basics:?})"
    );
    assert_eq!(
        basics[0], 0,
        "unnamed Plains slot must be 0 (basics={basics:?})"
    );
    assert_eq!(
        basics[3], 0,
        "unnamed Mountain slot must be 0 (basics={basics:?})"
    );
    assert_eq!(basics[1], island_id, "named Island keeps its id");
    assert_eq!(basics[4], forest_id, "named Forest keeps its id");
    assert_eq!(p.subtypes(1, 0), island_row.subtypes.as_slice());
    assert_eq!(p.subtypes(2, 0), forest_row.subtypes.as_slice());
    assert_eq!(p.subtypes(3, 0), bear_row.subtypes.as_slice());
}
