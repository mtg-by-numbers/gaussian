//! Commander-game attachment checks for `real_attached.rs`:
//! - `commander_games` runs `gx_bench::transition::n4::real_cmdr_play` over
//!   a seed slice and asserts `Attach` events occur (CR 301.5, 701.3a, 702.6a).
//! - `aura_commander_games` seats four legal mono-colour Commander decks
//!   (W, U, B, R) round-robin from the compiled pool with at least one
//!   non-control Aura and one control Aura (selected by shape: an
//!   `Ability::Static` with `Scope::Attached`, never by name) alongside
//!   Equipment, and asserts Aura casts, Aura attaches and `Attach` events
//!   occur (CR 303.4a, 608.3c, 613.1b, 701.3a).

use std::collections::BTreeMap;

use gx_bench::real::{Real, RealBook};
use gx_bench::real_cmdr::{BASICS, MAX_MANA_VALUE, SPELLS};
use gx_bench::transition::n4::{Policy, RealWorld, Seating, real_cmdr_play};
use gx_compile::layout::{Row, compile, identity_of, types};
use gx_compile::mech::attach;
use gx_core::control::{Outcome, game};
use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::statics::Scope;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::EventKind;
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

const FAMILY: &str = "Aura or Equipment";
const TURNS: u32 = 240;

fn count_attaches(ring: &gx_log::log::FullRing) -> usize {
    (ring.oldest()..ring.len())
        .filter_map(|i| ring.event(i))
        .filter(|e| e.kind & 0x7f == EventKind::Attach as u8)
        .count()
}

/// `Attach` rows whose attaching object (`a`, 701.3a) is a deck Aura, so
/// Equipment activations (702.6a) never count: `a` is the object that becomes
/// attached and `b` its host (emit `fold_attach`), and a real card keeps its
/// slot's `card` for the whole game (physical, D20), so reading that slot at
/// the end of the seed names the card the row attached. A token has no card id
/// in the deck and is skipped (111.7).
fn count_aura_attaches(ring: &gx_log::log::FullRing, ad: &AuraDecks<'_>, slots: &[Slot]) -> usize {
    (ring.oldest()..ring.len())
        .filter_map(|i| ring.event(i))
        .filter(|e| e.kind & 0x7f == EventKind::Attach as u8)
        .filter(|e| {
            let Some(s) = slots.get(usize::from(ObjRef::from_u32(e.a).slot)) else {
                return false;
            };
            if s.status & status::TOKEN != 0 {
                return false;
            }
            let card = usize::from(s.card);
            ad.aura_ids.contains(&card) || ad.ctrl_ids.contains(&card)
        })
        .count()
}

/// Runs `real_cmdr_play` over `seeds`, asserting zero allocations, a winner,
/// and at least one `Attach` event across the shard (CR 301.5, 701.3a, 702.6a).
pub(crate) fn commander_games(seeds: std::ops::RangeInclusive<u64>) {
    let mut ran = 0usize;
    let mut total_equipment = 0usize;
    let mut total_cast = 0u32;
    let mut total_equips = 0u32;
    let mut total_attaches = 0usize;
    for seed in seeds.clone() {
        let Some(r) = real_cmdr_play(seed, TURNS).expect("the game runs") else {
            println!("real_attached: SKIP: {}", ogram::ABSENT);
            return;
        };
        ran += 1;
        let ids = (1..=r.families.len()).filter(|&i| r.families[i - 1] == FAMILY);
        let (mut auras, mut equipment, mut fortifications, mut cast, mut equips) = (0, 0, 0, 0, 0);
        for id in ids {
            let kind = r.real.book.row(id as u16).map_or(0, |x| x.mech.attach);
            match kind {
                attach::AURA => auras += 1,
                attach::EQUIPMENT => equipment += 1,
                attach::FORTIFICATION => fortifications += 1,
                _ => {}
            }
            cast += r.reach.counts.cast[id];
            equips += r.reach.counts.activated[id];
        }
        let ring = &r.reach.ring;
        let attaches = count_attaches(ring);
        assert_eq!(r.stats.allocs, 0, "seed {seed}");
        assert!(r.stats.over && r.stats.winners != 0, "seed {seed}");
        println!(
            "real_attached: commander seed {seed} auras={auras} equipment={equipment} fortifications={fortifications} cast={cast} equip_activations={equips} attach_events={attaches} journal_from={}",
            ring.oldest()
        );
        total_equipment += equipment;
        total_cast += cast;
        total_equips += equips;
        total_attaches += attaches;
    }
    if ran > 0 {
        assert!(
            total_equipment > 0,
            "CR 301.5: seeds {seeds:?} seated no Equipment"
        );
        assert!(
            total_cast > 0 && total_equips > 0,
            "CR 301.5, 702.6a: seeds {seeds:?} cast={total_cast} equips={total_equips}"
        );
        assert!(
            total_attaches > 0,
            "CR 301.5, 701.3a: seeds {seeds:?} emitted no Attach event"
        );
    }
}

struct PoolCard<'a> {
    l: &'a Lowered,
    row: Row,
    identity: u8,
    family: &'static str,
}

struct AuraDecks<'a> {
    colours: [u8; 4],
    cards: Vec<&'a Lowered>,
    decks: [Vec<u16>; 4],
    commanders: [Option<u16>; 4],
    aura_ids: Vec<usize>,
    ctrl_ids: Vec<usize>,
    equip_ids: Vec<usize>,
}

fn is_attached_aura(p: &PoolCard<'_>, control: bool) -> bool {
    p.row.mech.attach == attach::AURA
        && p.row.mech.enchant == types::CREATURE
        && p.l.card.abilities.iter().any(|a| {
            matches!(
                a,
                Ability::Static(s)
                    if s.scope == Scope::Attached
                        && s.changes.contains(&Change::Control) == control
            )
        })
}

fn key<'a>(p: &PoolCard<'a>) -> (u8, &'a str) {
    (p.row.mana_value, p.l.oracle_id.as_str())
}

fn basics(pool: &[PoolCard<'_>]) -> [Option<usize>; 5] {
    let mut basic = [None::<usize>; 5];
    for (i, p) in pool.iter().enumerate() {
        let r = &p.row;
        if r.types & types::LAND != 0 && r.supertypes & 1 != 0 && r.abilities.len() == 1 {
            let c = usize::from(r.abilities[0].adds.first().map_or(u8::MAX, |a| a.0));
            if let Some(b) = basic.get_mut(c).filter(|b| b.is_none()) {
                *b = Some(i);
            }
        }
    }
    basic
}

fn commander_of(pool: &[PoolCard<'_>], c: u8) -> usize {
    (0..pool.len())
        .filter(|&i| {
            let r = &pool[i].row;
            r.types & types::CREATURE != 0 && r.supertypes & 2 != 0 && pool[i].identity == 1 << c
        })
        .min_by(|&a, &b| key(&pool[a]).cmp(&key(&pool[b])))
        .expect("a mono-colour legendary creature commander")
}

/// Round-robin spells of colour `c`, seating at least one control Aura (when
/// the colour has one) and one non-control Aura ahead of Equipment inside the
/// "Aura or Equipment" family so Auras are played alongside Equipment.
fn spells_with_auras(pool: &[PoolCard<'_>], c: u8, cmdr: usize) -> Vec<usize> {
    let mut by_family: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in pool.iter().enumerate() {
        if i != cmdr
            && p.row.types & types::LAND == 0
            && p.identity & !(1 << c) == 0
            && p.row.mana_value <= MAX_MANA_VALUE
        {
            by_family.entry(p.family).or_default().push(i);
        }
    }
    for (fam, v) in &mut by_family {
        v.sort_by(|&a, &b| key(&pool[a]).cmp(&key(&pool[b])));
        if *fam == FAMILY {
            let mut front = Vec::new();
            if let Some(pos) = v.iter().position(|&i| is_attached_aura(&pool[i], true)) {
                front.push(v.remove(pos));
            }
            if let Some(pos) = v.iter().position(|&i| is_attached_aura(&pool[i], false)) {
                front.push(v.remove(pos));
            }
            front.append(v);
            *v = front;
        }
    }
    let mut out = Vec::with_capacity(SPELLS);
    let deepest = by_family.values().map(Vec::len).max().unwrap_or(0);
    'rounds: for k in 0..deepest {
        for v in by_family.values() {
            if out.len() == SPELLS {
                break 'rounds;
            }
            if let Some(&i) = v.get(k) {
                out.push(i);
            }
        }
    }
    assert_eq!(out.len(), SPELLS, "colour {c} fills {SPELLS} spells");
    out
}

fn build_aura_decks<'a>(pool: &'a [PoolCard<'a>]) -> AuraDecks<'a> {
    let basic = basics(pool);
    // Include Blue (1) alongside W (0), B (2), R (3) so a mono-Blue control
    // Aura is colour-identity legal (CR 903.5c).
    let colours = [0u8, 1, 2, 3];
    let picked: [(usize, Vec<usize>, usize); 4] = core::array::from_fn(|k| {
        let c = colours[k];
        let cmdr = commander_of(pool, c);
        let spells = spells_with_auras(pool, c, cmdr);
        (cmdr, spells, basic[usize::from(c)].expect("basic land"))
    });
    let mut used: Vec<usize> = picked
        .iter()
        .flat_map(|(c, s, b)| core::iter::once(*c).chain(s.iter().copied()).chain([*b]))
        .collect();
    used.sort_unstable();
    used.dedup();
    let id_of = |i: usize| -> u16 { used.binary_search(&i).map_or(0, |k| k as u16 + 1) };
    let cards: Vec<&Lowered> = used.iter().map(|&i| pool[i].l).collect();
    let collect = |pred: fn(&PoolCard<'_>) -> bool| -> Vec<usize> {
        used.iter()
            .enumerate()
            .filter(|&(_, &i)| pred(&pool[i]))
            .map(|(k, _)| k + 1)
            .collect()
    };
    let aura_ids = collect(|p| is_attached_aura(p, false));
    let ctrl_ids = collect(|p| is_attached_aura(p, true));
    let equip_ids = collect(|p| p.row.mech.attach == attach::EQUIPMENT);
    assert!(!aura_ids.is_empty(), "CR 303.4: seated at least one Aura");
    assert!(
        !ctrl_ids.is_empty(),
        "CR 303.4, 613.1b: seated at least one control Aura"
    );
    assert!(
        !equip_ids.is_empty(),
        "CR 301.5: seated at least one Equipment"
    );
    let decks: [Vec<u16>; 4] = core::array::from_fn(|k| {
        let (_, s, b) = &picked[k];
        let mut d: Vec<u16> = s.iter().map(|&i| id_of(i)).collect();
        d.resize(SPELLS + BASICS, id_of(*b));
        d
    });
    let commanders: [Option<u16>; 4] = core::array::from_fn(|k| Some(id_of(picked[k].0)));
    AuraDecks {
        colours,
        cards,
        decks,
        commanders,
        aura_ids,
        ctrl_ids,
        equip_ids,
    }
}

fn play_aura_seed(ad: &AuraDecks<'_>, seed: u64) -> (u32, u32, usize, usize) {
    let book = RealBook::of(&ad.cards).expect("the cards compile");
    let real = Real {
        lowerable: book.len(),
        book,
        decks: ad.decks.clone(),
        names: Vec::new(),
        colours: ad.colours,
        spells: [SPELLS; 4],
        facts: Vec::new(),
    };
    let seating = Seating {
        libraries: ad.decks.clone(),
        commanders: ad.commanders,
        seed,
        commander: true,
        options: game::Options::DEFAULT,
        policy: Policy::Commander,
        record: true,
    };
    let (mut w, mut d) = RealWorld::seat(real, seating).expect("the game seats");
    let a = gx_alloc::check::arm();
    let mut res = Ok(());
    while w.stats.turns <= TURNS {
        match w.play_j::<Full>(&d) {
            Ok(Outcome::Decision(next)) => d = next,
            Ok(_) => break,
            Err(e) => {
                res = Err(e);
                break;
            }
        }
    }
    let allocs = a.disarm();
    res.unwrap_or_else(|e| panic!("aura commander seed {seed}: {e:?}"));
    assert_eq!(allocs, 0, "aura commander seed {seed}");
    assert!(
        w.stats.over && w.stats.winners != 0,
        "aura commander seed {seed}"
    );
    let reach = w.reach.as_ref().expect("recorded");
    let aura_cast: u32 = ad.aura_ids.iter().map(|&id| reach.counts.cast[id]).sum();
    let ctrl_cast: u32 = ad.ctrl_ids.iter().map(|&id| reach.counts.cast[id]).sum();
    let attaches = count_attaches(&reach.ring);
    let aura_attaches = count_aura_attaches(&reach.ring, ad, &w.store().slots);
    println!(
        "real_attached: aura-commander seed {seed} auras={} ctrl_auras={} equipment={} aura_cast={aura_cast} ctrl_cast={ctrl_cast} attach_events={attaches} aura_attach_events={aura_attaches}",
        ad.aura_ids.len(),
        ad.ctrl_ids.len(),
        ad.equip_ids.len()
    );
    (aura_cast, ctrl_cast, attaches, aura_attaches)
}

/// Four-seat Commander game (W, U, B, R) seating real Auras (including a
/// control Aura) and Equipment in the round-robin, verifying zero allocations,
/// Aura casts, a real Aura attaching (counted apart from Equipment), and
/// `Attach` events (CR 303.4a, 608.3c, 613.1b, 701.3a).
pub(crate) fn aura_commander_games(seeds: std::ops::RangeInclusive<u64>) {
    let Some(dir) = ogram::default_dir() else {
        println!("real_attached: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the faces decode");
    let st = gx_compile::filter::Subtypes::default();
    let pool: Vec<PoolCard<'_>> = all
        .iter()
        .filter_map(|l| {
            let row = compile(&l.card, &st).ok()?;
            Some(PoolCard {
                identity: identity_of(&[&l.card]),
                family: gx_compile::family::family(&l.card, &l.kinds, &row),
                l,
                row,
            })
        })
        .collect();
    let ad = build_aura_decks(&pool);
    let (mut aura_casts, mut attaches, mut aura_attaches) = (0u32, 0usize, 0usize);
    for seed in seeds.clone() {
        let (a, _, t, u) = play_aura_seed(&ad, seed);
        aura_casts += a;
        attaches += t;
        aura_attaches += u;
    }
    // measured, origin/main at 8571e886, seeds 1..=8: `ctrl_cast` is 1 at seed 1
    // and 0 at seeds 2..=8, so shard b casts no control Aura and a per-shard
    // `ctrl_casts > 0` cannot hold here; nothing is asserted about `ctrl_casts`,
    // and the control-Aura assertion is brief I1112b.
    assert!(
        aura_casts > 0,
        "CR 303.4a, 608.3c: seeds {seeds:?} cast no non-control Aura"
    );
    assert!(
        aura_attaches > 0,
        "CR 608.3c, 701.3a: seeds {seeds:?} resolved no Aura attached to its target"
    );
    assert!(
        attaches > 0,
        "CR 701.3a: seeds {seeds:?} emitted no Attach event"
    );
}
