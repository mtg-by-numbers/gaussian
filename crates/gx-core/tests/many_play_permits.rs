//! More than eight (and more than sixteen, overflowing `Listing::sources` and
//! streaming `PAGE`) distinct static play permissions on one seat work cleanly
//! without hitting `Capacity::Pool`, across all zones, overlapping/equal rules,
//! and undo rollback (CR 601.3, 118.9, 305.2, 609.4b; #7806).

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::filter::{Atom, Clause, Filter, MAX_ATOMS, MAX_CLAUSES, atom, cmp, needs, patch, sig};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::player_rule::{PlayerRule, kind, limited, permit};
use gx_prog::spell::{Ability, Spell, Timing, mana_bit};
use gx_state::event::emit::EmitStore;
use gx_state::event::{Event, mana, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};

const TOP: u8 = 13;
const FREE_HAND: u8 = 14;
const GRAVE_TYPE: u8 = 15;

const FILL: u16 = 1;
const BEAR_ID: u16 = 2;
const FIELD_ID: u16 = 3;
const RITE_ID: u16 = 4;
const BOLT_ID: u16 = 5;
const RELIC_ID: u16 = 6;
const SPARK_ID: u16 = 7;
const SPRING_ID: u16 = 8;

// Distinct non-matching dummy permission permanents (10..=25) with distinct subtype filters.
const DUMMY_BASE: u16 = 10;
const DUMMY_COUNT: u16 = 16;

// Active permission permanents placed past the 16th source.
const PERM_TOP_CREATURE_AND_LAND: u16 = 30;
const PERM_FREE_HAND_SORCERY: u16 = 31;
const PERM_GRAVE_PER_TYPE: u16 = 32;
const PERM_GRAVE_LAND: u16 = 33;
const PERM_SPEND_ANY_INSTANT: u16 = 34;
const PERM_LIMITED_GRAVE_INSTANT: u16 = 35;
const PERM_LIMITED_GRAVE_INSTANT_UNLIMITED: u16 = 36;
const PERM_LIMITED_HAND_FREE_ARTIFACT: u16 = 37;
const PERM_TOP_CREATURE_DUP: u16 = 38;

const GREEN_10: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 10)];

const fn type_filter(card_type: u16) -> Filter {
    let bits = (card_type as u128) << sig::TYPES;
    let mut clauses = [Clause {
        mask: 0,
        want: 0,
        patch: patch::NONE,
    }; MAX_CLAUSES];
    clauses[0] = Clause {
        mask: bits,
        want: bits,
        patch: patch::NONE,
    };
    Filter {
        clauses,
        n: 1,
        ..Filter::ANY
    }
}

const fn subtype_filter(sub: i16) -> Filter {
    let mut atoms = [Atom {
        kind: 0,
        cmp: 0,
        value: 0,
        clauses: 0,
    }; MAX_ATOMS];
    atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: sub,
        clauses: 0,
    };
    Filter {
        atoms,
        atoms_n: 1,
        needs: needs::SUBTYPES,
        ..Filter::ANY
    }
}

const RULE_TOP_CREATURE_AND_LAND: [PlayerRule; 2] = [
    PlayerRule {
        kind: kind::PLAY_FROM_TOP,
        n: permit::LOOK,
        filter: type_filter(ty::CREATURE),
    },
    PlayerRule {
        kind: kind::PLAY_FROM_TOP,
        n: permit::LOOK | permit::LANDS,
        filter: type_filter(ty::LAND),
    },
];
const RULE_FREE_HAND_SORCERY: [PlayerRule; 1] = [PlayerRule {
    kind: kind::CAST_FROM_HAND_FREE,
    n: 0,
    filter: type_filter(ty::SORCERY),
}];
const RULE_GRAVE_PER_TYPE: [PlayerRule; 1] = [PlayerRule {
    kind: kind::PLAY_FROM_GRAVE_PER_TYPE,
    n: 0,
    filter: Filter::ANY,
}];
const RULE_GRAVE_LAND: [PlayerRule; 1] = [PlayerRule {
    kind: kind::PLAY_LANDS_FROM_GRAVE,
    n: 0,
    filter: type_filter(ty::LAND),
}];
const RULE_SPEND_ANY_INSTANT: [PlayerRule; 1] = [PlayerRule {
    kind: kind::SPEND_ANY_TYPE,
    n: 0,
    filter: type_filter(ty::INSTANT),
}];
const RULE_LIMITED_GRAVE_INSTANT: [PlayerRule; 1] = [PlayerRule {
    kind: kind::PLAY_LIMITED,
    n: limited::GRAVE | limited::YOUR_TURN,
    filter: type_filter(ty::INSTANT),
}];
const RULE_LIMITED_GRAVE_INSTANT_UNLIMITED: [PlayerRule; 1] = [PlayerRule {
    kind: kind::PLAY_LIMITED,
    n: limited::GRAVE | limited::ANY_NUMBER,
    filter: type_filter(ty::INSTANT),
}];
const RULE_LIMITED_HAND_FREE_ARTIFACT: [PlayerRule; 1] = [PlayerRule {
    kind: kind::PLAY_LIMITED,
    n: limited::HAND | limited::FREE,
    filter: type_filter(ty::ARTIFACT),
}];
const RULE_TOP_CREATURE_DUP: [PlayerRule; 1] = [PlayerRule {
    kind: kind::PLAY_FROM_TOP,
    n: 0,
    filter: type_filter(ty::CREATURE),
}];

struct Book {
    add_mana: [Op; 2],
    dummies: [[PlayerRule; 1]; DUMMY_COUNT as usize],
}

impl Book {
    fn new() -> Self {
        let mut add_mana = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_mana).unwrap();
        let mut dummies = [[PlayerRule::NONE; 1]; DUMMY_COUNT as usize];
        for (i, slot) in dummies.iter_mut().enumerate() {
            let k = match i % 4 {
                0 => kind::PLAY_FROM_TOP,
                1 => kind::CAST_FROM_HAND_FREE,
                2 => kind::PLAY_LANDS_FROM_GRAVE,
                _ => kind::SPEND_ANY_TYPE,
            };
            slot[0] = PlayerRule {
                kind: k,
                n: if k == kind::PLAY_FROM_TOP {
                    permit::LOOK
                } else {
                    0
                },
                filter: subtype_filter(100 + i as i16),
            };
        }
        Self { add_mana, dummies }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c {
            BEAR_ID => ty::CREATURE,
            FIELD_ID | SPRING_ID => ty::LAND,
            RITE_ID => ty::SORCERY,
            BOLT_ID | SPARK_ID => ty::INSTANT,
            RELIC_ID => ty::ARTIFACT,
            FILL => 0,
            _ => ty::ENCHANTMENT,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(c),
            ..Face::default()
        }
    }

    fn has_player_rules(&self) -> bool {
        true
    }

    fn has_play_permits(&self) -> bool {
        true
    }

    fn player_rules(&self, c: u16, _: u8) -> &[PlayerRule] {
        if (DUMMY_BASE..DUMMY_BASE + DUMMY_COUNT).contains(&c) {
            return &self.dummies[usize::from(c - DUMMY_BASE)];
        }
        match c {
            PERM_TOP_CREATURE_AND_LAND => &RULE_TOP_CREATURE_AND_LAND,
            PERM_FREE_HAND_SORCERY => &RULE_FREE_HAND_SORCERY,
            PERM_GRAVE_PER_TYPE => &RULE_GRAVE_PER_TYPE,
            PERM_GRAVE_LAND => &RULE_GRAVE_LAND,
            PERM_SPEND_ANY_INSTANT => &RULE_SPEND_ANY_INSTANT,
            PERM_LIMITED_GRAVE_INSTANT => &RULE_LIMITED_GRAVE_INSTANT,
            PERM_LIMITED_GRAVE_INSTANT_UNLIMITED => &RULE_LIMITED_GRAVE_INSTANT_UNLIMITED,
            PERM_LIMITED_HAND_FREE_ARTIFACT => &RULE_LIMITED_HAND_FREE_ARTIFACT,
            PERM_TOP_CREATURE_DUP => &RULE_TOP_CREATURE_DUP,
            _ => &[],
        }
    }

    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, timing) = match c {
            // {1} creature
            BEAR_ID => ([0, 0, 0, 0, 0, 0, 0, 1], Timing::Sorcery),
            // {3}{R}{R} sorcery (only castable when free — we only ever have {G})
            RITE_ID => ([0, 0, 0, 2, 0, 0, 0, 3], Timing::Sorcery),
            // {U} instant (tests SPEND_ANY_TYPE with {G} mana in pool)
            BOLT_ID => ([0, 1, 0, 0, 0, 0, 0, 0], Timing::Instant),
            // {1} instant (tests PLAY_LIMITED from graveyard with {G} mana)
            SPARK_ID => ([0, 0, 0, 0, 0, 0, 0, 1], Timing::Instant),
            // {12} artifact (only castable free via PLAY_LIMITED hand — we only have 10 {G})
            RELIC_ID => ([0, 0, 0, 0, 0, 0, 0, 12], Timing::Sorcery),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing,
            ops: &self.add_mana[1..],
            routine: c,
            ..Spell::EMPTY
        })
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }

    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        if (c, i) != (SPRING_ID, 0) {
            return None;
        }
        let mut a = Ability {
            tap: true,
            mana: mana_bit(false, true, false, false),
            ..Ability::default()
        };
        a.effect.ops = &self.add_mana;
        a.effect.consts = &GREEN_10;
        a.effect.routine = 100 + c;
        Some(a)
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(100)?, 0, 0)
    }
}

type St = n4::Store;

struct World {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
    next_id: u32,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(n4::Derived::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new();
        let decks = [&[FILL; 20][..]; 4];
        g.set_rng(&Xoshiro256::from_seed(19));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &book, &mut *x);
        {
            let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let setup = game::Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start(&mut cx, &setup).unwrap();
        }
        Self {
            g,
            d,
            x,
            book,
            next_id: 300,
        }
    }

    /// Advances from game start to `seat`'s Main 1 priority, runs `setup` while
    /// in Main 1 (after opening shuffles and draw step), then taps `mana_land`
    /// so `seat` holds 10 green mana at a freshly posed priority decision.
    fn advance_to_main1_with_mana<R>(
        &mut self,
        seat: u8,
        mana_land: ObjRef,
        setup: impl FnOnce(&mut Self) -> R,
    ) -> (Decision, R) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
            .expect("step without pool stall");
        let dec = loop {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.regions().turn_plan.active == seat
                && self.g.regions().turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                break dec;
            }
            o = apply::<Undo, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .expect("apply without pool stall");
        };
        let extra = setup(self);
        let codes = self.legal_codes(dec);
        let tap = *codes
            .iter()
            .find(|&&c| {
                class_of(c) == class::MANA
                    && gx_core::control::activate::split(arg_of(c)).0 == mana_land.slot
            })
            .expect("mana land must be activatable");
        (self.take_code(dec, tap), extra)
    }

    fn refresh_priority(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
            .expect("step without pool stall")
        {
            Outcome::Decision(dec) if dec.kind == DecisionKind::Priority => dec,
            other => panic!("expected priority decision, got {other:?}"),
        }
    }

    fn put(&mut self, seat: u8, z: u8, pos: Pos, card: u16) -> ObjRef {
        let id = self.next_id;
        self.next_id += 1;
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, id, pack_dest(z, pos), Cause::Create)
            .with_seat(seat)
            .with_b(u32::from(card));
        let o = cx.emit_with(&ev, &[]).unwrap();
        let sl = &mut cx.g.slots[usize::from(o.slot)];
        sl.set_controller(seat);
        sl.set_owner(seat);
        sl.status &= !(status::SICK | status::TAPPED | status::TOKEN | status::COPY);
        o
    }

    fn legal_codes(&mut self, dec: Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let count = legal::fill(&mut cx, f, dec.kind);
        (0..count)
            .map(|i| legal::nth(&mut cx, f, dec.kind, i).unwrap())
            .collect()
    }

    fn take_code(&mut self, dec: Decision, code: u32) -> Decision {
        let idx = self
            .legal_codes(dec)
            .iter()
            .position(|&c| c == code)
            .expect("code must be in legal list") as u16;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = apply::<Undo, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
            dec.tag,
            idx,
        )
        .expect("apply action without pool stall");
        loop {
            let Outcome::Decision(d) = o else {
                panic!("expected decision, got {o:?}");
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = apply::<Undo, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                d.tag,
                0,
            )
            .expect("apply follow-up without pool stall");
        }
    }
}

fn cast_matches(code: u32, slot: u16, mode: u8) -> bool {
    if class_of(code) != class::CAST {
        return false;
    }
    let (c_slot, _face, c_mode) = gx_core::control::cast::split(arg_of(code));
    c_slot == slot && c_mode == mode
}

fn play_land_matches(code: u32, slot: u16) -> bool {
    class_of(code) == class::SPECIAL && gx_core::control::land::split(arg_of(code)).0 == slot
}

/// CR 601.3, 118.9, 305.2, 609.4b: a seat with 20+ distinct play permissions
/// (past the old pool cap of 8 and past `Listing::sources`'s 16-source cache)
/// lists and executes casts and land plays from library top, hand, and
/// graveyard without stalling.
#[test]
fn twenty_distinct_play_permissions_work_across_all_zones_without_stalling() {
    let mut w = World::new();
    let seat = w.g.turn_plan.active;
    let bf = zone::battlefield(4);
    let lib = zone::library(usize::from(seat));
    let hand = zone::hand(usize::from(seat));
    let yard = zone::graveyard(usize::from(seat));

    let mana_land = w.put(seat, bf, Pos::Bottom, SPRING_ID);
    // 16 distinct non-matching dummy permissions fill and overflow Listing::sources.
    for c in DUMMY_BASE..DUMMY_BASE + DUMMY_COUNT {
        w.put(seat, bf, Pos::Bottom, c);
    }
    // Add 7 more distinct active permissions past index 16 (24 permission rules total!).
    w.put(seat, bf, Pos::Bottom, PERM_TOP_CREATURE_AND_LAND);
    w.put(seat, bf, Pos::Bottom, PERM_FREE_HAND_SORCERY);
    w.put(seat, bf, Pos::Bottom, PERM_GRAVE_PER_TYPE);
    w.put(seat, bf, Pos::Bottom, PERM_GRAVE_LAND);
    w.put(seat, bf, Pos::Bottom, PERM_SPEND_ANY_INSTANT);
    w.put(seat, bf, Pos::Bottom, PERM_LIMITED_GRAVE_INSTANT);
    w.put(seat, bf, Pos::Bottom, PERM_LIMITED_HAND_FREE_ARTIFACT);

    let hand_sorcery = w.put(seat, hand, Pos::Bottom, RITE_ID);
    let hand_instant = w.put(seat, hand, Pos::Bottom, BOLT_ID);
    let hand_artifact = w.put(seat, hand, Pos::Bottom, RELIC_ID);
    let yard_creature = w.put(seat, yard, Pos::Bottom, BEAR_ID);
    let yard_instant = w.put(seat, yard, Pos::Bottom, SPARK_ID);
    let yard_land = w.put(seat, yard, Pos::Bottom, FIELD_ID);

    // Stepping into Main 1 runs before_priority -> top_permit::look without Pool stall!
    // Place library-top cards in Main 1 (after opening shuffles), then tap mana land.
    let (dec, (top_creature, top_land)) = w.advance_to_main1_with_mana(seat, mana_land, |w| {
        let tc = w.put(seat, lib, Pos::Top, BEAR_ID);
        let tl = w.put(seat, lib, Pos::Top, FIELD_ID);
        (tc, tl)
    });
    assert_eq!(dec.seat, seat);
    let codes = w.legal_codes(dec);

    assert!(
        codes.iter().any(|&c| play_land_matches(c, top_land.slot)),
        "top land must be playable via PLAY_FROM_TOP|LANDS past 16th source"
    );
    assert!(
        codes
            .iter()
            .any(|&c| cast_matches(c, hand_sorcery.slot, FREE_HAND)),
        "hand sorcery must be castable free via CAST_FROM_HAND_FREE past 16th source"
    );
    assert!(
        codes.iter().any(|&c| cast_matches(c, hand_instant.slot, 0)),
        "hand {{U}} instant must be castable with {{G}} via SPEND_ANY_TYPE past 16th source"
    );
    assert!(
        codes
            .iter()
            .any(|&c| cast_matches(c, hand_artifact.slot, FREE_HAND)),
        "hand artifact must be castable free via PLAY_LIMITED past 16th source"
    );
    assert!(
        codes
            .iter()
            .any(|&c| cast_matches(c, yard_creature.slot, GRAVE_TYPE)),
        "graveyard creature must be castable via PLAY_FROM_GRAVE_PER_TYPE past 16th source"
    );
    assert!(
        codes
            .iter()
            .any(|&c| cast_matches(c, yard_instant.slot, GRAVE_TYPE)),
        "graveyard instant must be castable via PLAY_LIMITED past 16th source"
    );
    assert!(
        codes.iter().any(|&c| play_land_matches(c, yard_land.slot)),
        "graveyard land must be playable past 16th source"
    );

    // Play the top land, revealing top_creature underneath it, then cast top_creature.
    let play_top = *codes
        .iter()
        .find(|&&c| play_land_matches(c, top_land.slot))
        .unwrap();
    let dec_after = w.take_code(dec, play_top);
    assert_eq!(
        w.g.slots[usize::from(top_land.slot)].zone, bf,
        "top land enters battlefield after play"
    );
    let codes_after = w.legal_codes(dec_after);
    let cast_top = *codes_after
        .iter()
        .find(|&&c| cast_matches(c, top_creature.slot, TOP))
        .expect("creature underneath top land is now castable via PLAY_FROM_TOP");
    let _ = w.take_code(dec_after, cast_top);
    assert_eq!(
        w.g.slots[usize::from(top_creature.slot)].zone,
        zone::stack(4),
        "top creature is on the stack"
    );
}

/// CR 601.3, 305.2: overlapping and duplicate permissions beyond 16 sources:
/// - duplicate top permissions offer one cast, not duplicates;
/// - an unlimited `PLAY_LIMITED` past slot 16 takes precedence over a counted
///   one so the counted use is preserved;
/// - a `PLAY_LANDS_FROM_GRAVE` past slot 16 takes precedence over
///   `PLAY_FROM_GRAVE_PER_TYPE`'s land bit;
/// - two `PLAY_FROM_GRAVE_PER_TYPE` permanents past slot 16 grant two creature
///   casts (and not three).
#[test]
fn overlapping_and_equal_permissions_preserve_allowances_and_avoid_duplicates() {
    let mut w = World::new();
    let seat = w.g.turn_plan.active;
    let bf = zone::battlefield(4);
    let lib = zone::library(usize::from(seat));
    let yard = zone::graveyard(usize::from(seat));

    let mana_land = w.put(seat, bf, Pos::Bottom, SPRING_ID);
    for c in DUMMY_BASE..DUMMY_BASE + DUMMY_COUNT {
        w.put(seat, bf, Pos::Bottom, c);
    }
    // 10 duplicate PLAY_FROM_TOP creature permissions.
    for _ in 0..10 {
        w.put(seat, bf, Pos::Bottom, PERM_TOP_CREATURE_DUP);
    }
    // Counted PLAY_LIMITED before unlimited PLAY_LIMITED (both past slot 16!).
    let counted_lim = w.put(seat, bf, Pos::Bottom, PERM_LIMITED_GRAVE_INSTANT);
    w.put(seat, bf, Pos::Bottom, PERM_LIMITED_GRAVE_INSTANT_UNLIMITED);
    // Two PLAY_FROM_GRAVE_PER_TYPE permanents, followed by PLAY_LANDS_FROM_GRAVE.
    let per_type_1 = w.put(seat, bf, Pos::Bottom, PERM_GRAVE_PER_TYPE);
    let per_type_2 = w.put(seat, bf, Pos::Bottom, PERM_GRAVE_PER_TYPE);
    w.put(seat, bf, Pos::Bottom, PERM_GRAVE_LAND);

    let yard_inst_1 = w.put(seat, yard, Pos::Bottom, SPARK_ID);
    let yard_c1 = w.put(seat, yard, Pos::Bottom, BEAR_ID);
    let yard_c2 = w.put(seat, yard, Pos::Bottom, BEAR_ID);
    let yard_c3 = w.put(seat, yard, Pos::Bottom, BEAR_ID);
    let yard_land = w.put(seat, yard, Pos::Bottom, FIELD_ID);

    let (dec, top_creature) = w.advance_to_main1_with_mana(seat, mana_land, |w| {
        w.put(seat, lib, Pos::Top, BEAR_ID)
    });

    // 1. 10 duplicate PLAY_FROM_TOP permissions produce exactly 1 TOP cast code.
    let codes = w.legal_codes(dec);
    let top_offers = codes
        .iter()
        .filter(|&&c| cast_matches(c, top_creature.slot, TOP))
        .count();
    assert_eq!(top_offers, 1, "equal permissions offer one cast, not ten");

    // 2. Playing graveyard land uses PLAY_LANDS_FROM_GRAVE (not per_type_1's land bit).
    let play_land = *codes
        .iter()
        .find(|&&c| play_land_matches(c, yard_land.slot))
        .unwrap();
    let dec = w.take_code(dec, play_land);
    let r = w.g.regions();
    assert!(
        !r.links.iter().any(|l| l.link
            == gx_core::marks::link::PERMIT_TYPES
            && (l.owner == per_type_1.to_u32() || l.owner == per_type_2.to_u32())),
        "PLAY_LANDS_FROM_GRAVE past slot 16 must preserve PLAY_FROM_GRAVE_PER_TYPE land bit"
    );

    // 3. Casting graveyard instant prefers unlimited PLAY_LIMITED over counted one.
    let codes = w.legal_codes(dec);
    let cast_inst = *codes
        .iter()
        .find(|&&c| cast_matches(c, yard_inst_1.slot, GRAVE_TYPE))
        .unwrap();
    let dec = w.take_code(dec, cast_inst);
    assert!(
        !w.g.regions().links.iter().any(|l| {
            l.link == gx_core::marks::link::PERMIT_TYPES && l.owner == counted_lim.to_u32()
        }),
        "unlimited PLAY_LIMITED past slot 16 must preserve counted PLAY_LIMITED use"
    );
    // Pass around so the instant resolves and stack empties for sorcery-speed creatures.
    let mut dec = dec;
    for _ in 0..4 {
        let pass = w.legal_codes(dec)[0];
        dec = w.take_code(dec, pass);
    }

    // 4. Two PLAY_FROM_GRAVE_PER_TYPE permanents allow two creature casts, not three.
    let cast_c1 = *w
        .legal_codes(dec)
        .iter()
        .find(|&&c| cast_matches(c, yard_c1.slot, GRAVE_TYPE))
        .expect("1st graveyard creature offered");
    let mut dec = w.take_code(dec, cast_c1);
    for _ in 0..4 {
        let pass = w.legal_codes(dec)[0];
        dec = w.take_code(dec, pass);
    }
    let cast_c2 = *w
        .legal_codes(dec)
        .iter()
        .find(|&&c| cast_matches(c, yard_c2.slot, GRAVE_TYPE))
        .expect("2nd graveyard creature offered via 2nd per-type source");
    let mut dec = w.take_code(dec, cast_c2);
    for _ in 0..4 {
        let pass = w.legal_codes(dec)[0];
        dec = w.take_code(dec, pass);
    }
    assert!(
        !w.legal_codes(dec)
            .iter()
            .any(|&c| cast_matches(c, yard_c3.slot, GRAVE_TYPE)),
        "3rd graveyard creature must not be offered once both per-type sources spent creature"
    );
}

/// CR 601.3: rolling back an undo mark restores burned per-turn allowances when
/// >16 play permissions are active.
#[test]
fn undo_rollback_restores_burned_allowance_with_many_permissions() {
    let mut w = World::new();
    let seat = w.g.turn_plan.active;
    let bf = zone::battlefield(4);
    let yard = zone::graveyard(usize::from(seat));

    let mana_land = w.put(seat, bf, Pos::Bottom, SPRING_ID);
    for c in DUMMY_BASE..DUMMY_BASE + DUMMY_COUNT {
        w.put(seat, bf, Pos::Bottom, c);
    }
    w.put(seat, bf, Pos::Bottom, PERM_GRAVE_PER_TYPE);
    w.put(seat, bf, Pos::Bottom, PERM_LIMITED_GRAVE_INSTANT);

    let yard_c1 = w.put(seat, yard, Pos::Bottom, BEAR_ID);
    let yard_c2 = w.put(seat, yard, Pos::Bottom, BEAR_ID);
    let yard_i1 = w.put(seat, yard, Pos::Bottom, SPARK_ID);
    let yard_i2 = w.put(seat, yard, Pos::Bottom, SPARK_ID);

    let (dec, ()) = w.advance_to_main1_with_mana(seat, mana_land, |_| {});
    let before_codes = w.legal_codes(dec);
    let cast_c1 = *before_codes
        .iter()
        .find(|&&c| cast_matches(c, yard_c1.slot, GRAVE_TYPE))
        .expect("graveyard creature offered before mark");
    let cast_i1 = *before_codes
        .iter()
        .find(|&&c| cast_matches(c, yard_i1.slot, GRAVE_TYPE))
        .expect("graveyard instant offered before mark");

    // Open an undo mark, cast the graveyard creature, verify allowance is spent, then roll back.
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("open undo mark");
    let mut dec_cast = w.take_code(dec, cast_c1);
    for _ in 0..4 {
        let pass = w.legal_codes(dec_cast)[0];
        dec_cast = w.take_code(dec_cast, pass);
    }
    assert!(
        !w.legal_codes(dec_cast)
            .iter()
            .any(|&c| cast_matches(c, yard_c2.slot, GRAVE_TYPE)),
        "creature allowance must be spent before rollback"
    );
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut [], &[])
        .expect("rollback undo mark");
    let dec = w.refresh_priority();
    let after_undo_c = w.legal_codes(dec);
    assert!(
        after_undo_c
            .iter()
            .any(|&c| cast_matches(c, yard_c1.slot, GRAVE_TYPE)),
        "creature allowance must be restored after rollback"
    );

    // Same undo rollback check for counted PLAY_LIMITED past slot 16.
    let mark2 = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("open undo mark 2");
    let dec_inst = w.take_code(dec, cast_i1);
    assert!(
        !w.legal_codes(dec_inst)
            .iter()
            .any(|&c| cast_matches(c, yard_i2.slot, GRAVE_TYPE)),
        "limited instant allowance must be spent before rollback"
    );
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark2, &mut [], &[])
        .expect("rollback undo mark 2");
    let dec = w.refresh_priority();
    let after_undo_i = w.legal_codes(dec);
    assert!(
        after_undo_i
            .iter()
            .any(|&c| cast_matches(c, yard_i1.slot, GRAVE_TYPE)),
        "limited instant allowance must be restored after rollback"
    );
}
