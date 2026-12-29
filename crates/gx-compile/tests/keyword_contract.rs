//! The keyword expansion contract table (`gx_compile::keyword::CONTRACT`)
//! stays honest against `Keyword::of`, `keyword_bit`, CR 702 ids, and the
//! citing scenarios under `scenarios/702/`.

gx_alloc::install!();

use std::path::{Path, PathBuf};

use gx_compile::keyword::CONTRACT;
use gx_compile::layout::keyword_bit;
use gx_ir::keyword::Keyword;

/// Every keyword the front end accepts, once: the unit variants of
/// `gx_ir::keyword::Keyword` (`front_name` names each).
const ALL_UNIT: [Keyword; 28] = [
    Keyword::Flying,
    Keyword::Reach,
    Keyword::FirstStrike,
    Keyword::DoubleStrike,
    Keyword::Deathtouch,
    Keyword::Lifelink,
    Keyword::Trample,
    Keyword::Vigilance,
    Keyword::Haste,
    Keyword::Menace,
    Keyword::Defender,
    Keyword::Indestructible,
    Keyword::Infect,
    Keyword::Wither,
    Keyword::Fear,
    Keyword::Intimidate,
    Keyword::Shadow,
    Keyword::Horsemanship,
    Keyword::Skulk,
    Keyword::Decayed,
    Keyword::Flash,
    Keyword::Hexproof,
    Keyword::Shroud,
    Keyword::Devoid,
    Keyword::TrampleOverPlaneswalkers,
    Keyword::Exalted,
    Keyword::Flanking,
    Keyword::Phasing,
];

/// The oracle-grammar `Keyword::<name>` kind of `k`, or `None` when `k` carries
/// a parameter and so has no `Keyword::<name>` kind.
///
/// The match is exhaustive on purpose (no `_` arm): a new `Keyword` variant
/// fails to compile here until it is placed, so the contract below cannot drift
/// from the enum behind a copied list.
fn front_name(k: &Keyword) -> Option<&'static str> {
    use Keyword as K;
    match k {
        K::Flying => Some("Flying"),
        K::Reach => Some("Reach"),
        K::FirstStrike => Some("FirstStrike"),
        K::DoubleStrike => Some("DoubleStrike"),
        K::Deathtouch => Some("Deathtouch"),
        K::Lifelink => Some("Lifelink"),
        K::Trample => Some("Trample"),
        K::Vigilance => Some("Vigilance"),
        K::Haste => Some("Haste"),
        K::Menace => Some("Menace"),
        K::Defender => Some("Defender"),
        K::Indestructible => Some("Indestructible"),
        K::Infect => Some("Infect"),
        K::Wither => Some("Wither"),
        K::Fear => Some("Fear"),
        K::Intimidate => Some("Intimidate"),
        K::Shadow => Some("Shadow"),
        K::Horsemanship => Some("Horsemanship"),
        K::Skulk => Some("Skulk"),
        K::Decayed => Some("Decayed"),
        K::Flash => Some("Flash"),
        K::Hexproof => Some("Hexproof"),
        K::Shroud => Some("Shroud"),
        K::Devoid => Some("Devoid"),
        K::TrampleOverPlaneswalkers => Some("TrampleOverPlaneswalkers"),
        K::Exalted => Some("Exalted"),
        K::Flanking => Some("Flanking"),
        K::Phasing => Some("Phasing"),
        // Gift lowers from its own `Ability::Gift` node, not a keyword kind.
        K::Gift => None,
        // The rest take a parameter, so the front end writes the argument after
        // the kind instead of naming a `Keyword::<name>` kind.
        K::Protection(_) => None, // 702.16a: the colours of a protection mask
        K::ProtectionFrom(_) => None, // 702.16a: the objects a quality matches
        K::ProtectionKeeps(..) => None, // 702.16n: the quality and the Auras it leaves
        K::ProtectionOutsideIdentity => None, // 702.16a, 903.4: the colours a commander lacks
        K::Landwalk(_) => None,   // 702.14a: the basic land types walked
        K::Enchant(_) => None,    // 702.5a: the hosts the Aura may enchant
        K::Equip(_) => None,      // 702.6a: the equip mana cost
        K::EquipWhere { .. } => None, // 702.6a, 702.6c: the cost and the target filter
        K::Fortify(_) => None,    // 702.67a: the fortify mana cost
        K::Morph(_) => None,      // 702.37a: the turn-face-up mana cost
        K::Disguise(_) => None,   // 702.168a: the turn-face-up mana cost
        K::Ward(_) => None,       // 702.21a: the ward mana cost
        K::WardLife(_) => None,   // 702.21a: the N of ward - pay N life
        K::WardCost(_) => None,   // 702.21a: a ward cost of other parts
        K::Toxic(_) => None,      // 702.164a: the N of toxic N
        // Seam 12-04: each arrives as a `Mechanic` node, not a
        // `Keyword::<name>` kind; compile refuses each by name until its lane
        // (read ahead, 702.155a, is built: it lowers from its `Mechanic`).
        K::ReadAhead => None,       // 702.155a
        K::Fuse => None,            // 702.102a
        K::Aftermath => None,       // 702.127a
        K::Daybound => None,        // 702.145a
        K::Nightbound => None,      // 702.145a
        K::Mutate(_) => None,       // 702.140a: the mutate mana cost
        K::Encore(_) => None,       // 702.141a: the encore mana cost
        K::EncoreCost(_) => None,   // 702.141a: an encore cost not plain mana
        K::Reconfigure(_) => None,  // 702.151a: the reconfigure mana cost
        K::Unearth(_) => None,      // 702.84a: the unearth mana cost
        K::EnchantWhere(_) => None, // 702.5a: the filter the Aura may enchant
        K::EnchantPlayer(_) => None, // 702.5d: the relation of the player enchanted
        // M1P-0b (seam M1P): the keywords lane builds these.
        K::HexproofFrom(_) => None, // 702.11d: the objects a quality matches
        K::Changeling => None,      // 702.73a
        K::Dethrone => None,        // 702.105a
        K::Myriad => None,          // 702.116a
        // Rules chunk r12: the partner abilities arrive as a `DeckRule` node,
        // not a `Keyword::<name>` kind (`gx-front::lower::cmdr::deck_rule`).
        K::Partner => None,          // 702.124h
        K::PartnerText(_) => None,   // 702.124i: the text's id
        K::PartnerWith(_) => None,   // 702.124j: the partner's name
        K::VentureOnlyByName => None, // 701.49d: a dungeon's flag, no keyword of 702
        K::ChooseBackground => None, // 702.124k
        K::DoctorsCompanion => None, // 702.124m
        // Rules chunk r27: a `Mechanic` node (`gx-front::lower::mech::kw3::unearth`).
        K::Madness(_) => None, // 702.35a: the madness mana cost
        K::Miracle(_) => None, // 702.94a: the miracle mana cost
        // Rules sub-orch run 34: a `Mechanic` node (`gx-front::lower::mech::kw3::kw4::foretell`).
        K::Foretell(_) => None, // 702.143a: the foretell cost
        // Rules sub-orch run 41: a `Mechanic` node (`gx-front::lower::mech::kw3::kw4`).
        K::Plot(_) => None, // 702.170a: the plot cost
        // Rules sub-orch run 31: a `Mechanic` node (`gx-front::lower::mech::kw3::unearth`).
        K::Rebound => None, // 702.88a
        // Rules chunk r28: a `Mechanic` node (`gx-front::lower::mech::kw3::kw4::suspend`).
        K::Suspend(..) => None, // 702.62a: time counters and the cost
        // Rules chunk r29: bestow arrives as a `Mechanic` node with its cost.
        K::Bestow(_) => None, // 702.103a: the bestow mana cost
        // CR 702.61: split second arrives as a `Mechanic` node (`gx-front::lower::mech`).
        K::SplitSecond => None, // 702.61a
        // CR 702.22: banding arrives as a `Mechanic` node (`gx-front::lower::mech`).
        K::Banding => None, // 702.22a
        K::Word(_) => None, // a marker beside the abilities of its keyword
        // CR 702.52a: dredge arrives as a `Mechanic` node (`gx-front::lower::mech`).
        K::Dredge(_) => None, // 702.52a: the card count
        // CR 702.47a: splice arrives as a `Mechanic` node (`gx-front::lower::mech`).
        K::Splice { .. } => None, // 702.47a: the quality and the cost
        // CR 702.37b: megamorph arrives as a `Mechanic` node with its cost.
        K::Megamorph(_) => None, // 702.37b: the turn-face-up mana cost
        K::Annihilator(_) => None, // 702.86a: the sacrifice count
        K::StartYourEngines => None, // 702.179a: Start your engines!
        // #5218: markers the front end pushes beside the expansion of a
        // printed kicker, prowess, cascade or cumulative upkeep.
        K::Kicker | K::Prowess | K::Cascade | K::CumulativeUpkeep => None,
    }
}

fn scenarios_702() -> PathBuf {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        cands.push(cwd.join("scenarios/702"));
    }
    if let Some(m) = option_env!("CARGO_MANIFEST_DIR") {
        cands.push(Path::new(m).join("../../scenarios/702"));
    }
    cands
        .into_iter()
        .find(|p| p.is_dir())
        .expect("scenarios/702 directory")
}

fn has_702_shape(cr: &str) -> bool {
    let Some(rest) = cr.strip_prefix("702.") else {
        return false;
    };
    let digits = rest
        .strip_suffix(|c: char| c.is_ascii_lowercase())
        .unwrap_or(rest);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

#[test]
fn every_keyword_the_front_end_accepts_has_a_row() {
    for k in ALL_UNIT {
        let name = front_name(&k).unwrap_or_else(|| panic!("{k:?} has no front-end name"));
        assert_eq!(
            Keyword::of(name),
            Some(k.clone()),
            "Keyword::of({name:?}) must round-trip to {k:?}"
        );
        let count = CONTRACT.iter().filter(|row| row.kind == name).count();
        assert_eq!(count, 1, "CONTRACT must have exactly one row for {name}");
    }
    assert_eq!(
        CONTRACT.len(),
        ALL_UNIT.len(),
        "CONTRACT holds exactly one row per unit keyword"
    );
}

#[test]
fn a_parameterised_keyword_has_no_front_name_and_no_row() {
    let parameterised = [
        Keyword::Protection(0),
        Keyword::ProtectionFrom(Box::new(gx_ir::filter::Filter::Any)),
        Keyword::ProtectionKeeps(Box::new(gx_ir::filter::Filter::Any), gx_ir::keyword::KeptAuras::All),
        Keyword::ProtectionOutsideIdentity,
        Keyword::Landwalk(0),
        Keyword::Enchant(gx_ir::keyword::Hosts {
            types: 0,
            controller: None,
        }),
        Keyword::Equip(gx_ir::cost::ManaCost::default()),
        Keyword::Fortify(gx_ir::cost::ManaCost::default()),
        Keyword::Morph(gx_ir::cost::ManaCost::default()),
        Keyword::Megamorph(gx_ir::cost::ManaCost::default()),
        Keyword::Disguise(gx_ir::cost::ManaCost::default()),
        Keyword::Ward(gx_ir::cost::ManaCost::default()),
        Keyword::WardLife(1),
        Keyword::WardCost(Box::default()),
        Keyword::Toxic(1),
        Keyword::Annihilator(1),
    ];
    for k in parameterised {
        assert_eq!(front_name(&k), None, "{k:?} takes a parameter");
        assert!(
            !CONTRACT
                .iter()
                .any(|row| Keyword::of(row.kind) == Some(k.clone())),
            "CONTRACT must have no row for the parameterised {k:?}"
        );
    }
}

#[test]
fn a_rows_bit_is_the_keywords_bit() {
    let mut used = 0u64;
    let mut bitless: Vec<&str> = Vec::new();
    for row in CONTRACT {
        let kw = Keyword::of(row.kind).expect("row.kind must be accepted by Keyword::of");
        assert_eq!(
            keyword_bit(kw),
            row.bit,
            "CONTRACT bit for {} disagrees with keyword_bit",
            row.kind
        );
        if row.bit == 0 {
            bitless.push(row.kind);
        } else {
            assert_eq!(
                row.bit.count_ones(),
                1,
                "CONTRACT bit for {} must set exactly one bit",
                row.kind
            );
            assert_eq!(
                used & row.bit,
                0,
                "CONTRACT bit for {} collides with another row",
                row.kind
            );
            used |= row.bit;
        }
    }
    assert_eq!(
        bitless,
        ["TrampleOverPlaneswalkers"],
        "only TrampleOverPlaneswalkers expands without its own signature bit"
    );
}

#[test]
fn a_rows_cr_id_has_the_702_shape() {
    for row in CONTRACT {
        assert!(
            has_702_shape(row.cr),
            "CONTRACT cr for {} ({:?}) does not have the 702.<digits>[a-z] shape",
            row.kind,
            row.cr
        );
    }
}

#[test]
fn a_rows_proof_scenario_exists_and_cites_the_rule() {
    let dir = scenarios_702();
    for row in CONTRACT {
        let Some(file) = row.proof else {
            continue;
        };
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} proof {}: {e}", row.kind, path.display()));
        let cited = text.lines().any(|line| {
            let mut toks = line.split_whitespace();
            toks.next() == Some("cites") && toks.any(|t| t == row.cr)
        });
        assert!(
            cited,
            "{} proof {} does not cite {} as a whole token",
            row.kind, file, row.cr
        );
    }
}

#[test]
fn unproven_keywords_are_counted() {
    let unproven = CONTRACT.iter().filter(|row| row.proof.is_none()).count();
    eprintln!("unproven keywords: {unproven}/{}", CONTRACT.len());
    assert_eq!(
        unproven, 0,
        "every keyword in CONTRACT has a citing scenario"
    );
}
