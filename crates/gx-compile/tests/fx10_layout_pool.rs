//! Layout fixes over the pool (fx10, real data): every compiled face keeps
//! each ability row's token and effect tables equal to its source ability's
//! (B2), and the counts of faces the colour-choice (#441, CR 605.1a) and
//! equip-cost identity (#450, CR 903.4) fixes move are printed. Fails, never
//! skips, when the release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity, identity_of, several};
use gx_compile::{effects, tokens};
use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::effect::Body;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

/// Whether `a` is a triggered ability scoped to its owner's graveyard (CR
/// 113.6b): it compiles to a trigger row, not an ability row.
fn yard_trigger(a: &Ability) -> bool {
    // A graveyard trigger, static, entry grant, or a cost change of both zones, is no ability row (CR 113.6b, 614.1c).
    matches!(a, Ability::Scoped(x) if matches!(x.ability, Ability::Triggered { .. } | Ability::Static(_) | Ability::CostMod(_) | Ability::Enter(_)))
}

/// How many ability rows `a` compiles to, and whether it is a keyword that
/// adds one (equip, fortify), or a scoped ability, which carries its wrapped
/// activated ability's tables.
fn rows_of(a: &Ability, twins: bool) -> usize {
    match a {
        a if yard_trigger(a) => 0,
        Ability::Keyword(
            Keyword::Equip(_)
            | Keyword::Fortify(_)
            | Keyword::Unearth(_)
            | Keyword::Encore(_),
        )
        | Ability::Scoped(_) => 1,
        // CR 702.151a: reconfigure's attach and unattach.
        Ability::Keyword(Keyword::Reconfigure(_)) => 2,
        // CR 602.2b: a cost paid one way of several is a row for each way.
        Ability::Keyword(Keyword::EquipWhere { cost, .. }) => {
            several(cost, &Limits::default(), &Body::default(), &Subtypes::default())
                .expect("compiled")
                .map_or(1, |v| v.len())
        }
        Ability::Activated { cost, limits, body } => {
            several(cost, limits, body, &Subtypes::default())
                .expect("compiled")
                .map_or(1, |v| {
                    // CR 106.7: the row for no type to produce, when the face has room.
                    v.len() - v.iter().filter(|p| !twins && gx_compile::layout::is_could_none(&p.1)).count()
                })
        }
        _ => 0,
    }
}

/// The tables each row must carry, in row order, as text: empty for a
/// keyword row (unearth's: its haste grant), the source ability's for an activated or scoped one.
fn expected(c: &Card, st: &Subtypes, twins: bool) -> Vec<(String, String)> {
    let tok = tokens::rows(c, st).expect("compiled");
    let eff = effects::rows(c, st).expect("compiled");
    let (mut t, mut e) = (tok.abilities.iter(), eff.abilities.iter());
    let mut out = Vec::new();
    for a in &c.abilities {
        let own = match a {
            Ability::Activated { .. } => (
                format!("{:?}", t.next().expect("a token table")),
                format!("{:?}", e.next().expect("an effect table")),
            ),
            Ability::Scoped(x) if !yard_trigger(a) => {
                let face = Card {
                    abilities: vec![x.ability.clone()],
                    ..Card::default()
                };
                let st_tok = tokens::rows(&face, st).expect("compiled");
                let st_eff = effects::rows(&face, st).expect("compiled");
                (
                    format!("{:?}", st_tok.abilities.first().expect("a token table")),
                    format!("{:?}", st_eff.abilities.first().expect("an effect table")),
                )
            }
            // CR 702.84a: unearth's row carries its haste grant.
            Ability::Keyword(Keyword::Unearth(_)) => (
                format!("{:?}", Vec::<()>::new()),
                format!(
                    "{:?}",
                    gx_compile::cycling::unearth::table(st).expect("compiled")
                ),
            ),
            // CR 702.141a: encore's row carries its haste grant and its attack part.
            Ability::Keyword(Keyword::Encore(_)) => (
                format!("{:?}", Vec::<()>::new()),
                format!(
                    "{:?}",
                    gx_compile::mech::encore::table(st).expect("compiled")
                ),
            ),
            _ => (
                format!("{:?}", Vec::<()>::new()),
                format!("{:?}", Vec::<()>::new()),
            ),
        };
        out.extend(std::iter::repeat_n(own, rows_of(a, twins)));
    }
    out
}

/// The colours of every colour choice in `c`'s abilities, WUBRG bits.
fn choice_bits(c: &Card) -> u8 {
    use gx_ir::effect::Effect;
    c.abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Activated { body, .. } | Ability::Triggered { body, .. } => Some(body),
            _ => None,
        })
        .flat_map(|b| &b.effects)
        .filter_map(|e| match e {
            Effect::AddManaChoice { colours, .. } => Some(colours),
            _ => None,
        })
        .flatten()
        .filter(|m| (**m as u8) < 5)
        .fold(0, |b, m| b | 1u8 << (*m as u8))
}

#[test]
fn every_row_carries_its_own_ability_tables() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let release = rel.color_identities().expect("the source decodes");
    let (mut off_before, mut off_after) = (0, 0);
    let (mut faces, mut bad, mut choice, mut moved) = (0, 0, 0, 0);
    // CR 903.4: a melded card's identity includes its two halves'; the release says so for the
    // melded cards with no colour indicator, which hold no symbol of their own.
    let halves = |l: &lower::Lowered| -> Vec<&Card> {
        let named = |h: &&lower::Lowered| h.meld.as_ref().is_some_and(|(_, r)| *r == l.name);
        cards.iter().filter(named).map(|h| &h.card).collect()
    };
    for l in cards.iter() {
        st.next_judged();
        let mut bare = l.card.clone();
        bare.abilities
            .retain(|a| {
            !matches!(
                a,
                Ability::Keyword(
                    Keyword::Equip(_)
                        | Keyword::EquipWhere { .. }
                        | Keyword::Fortify(_)
                        | Keyword::Reconfigure(_)
                )
            )
        });
        moved += usize::from(identity(&bare) != identity(&l.card));
        match compile(&l.card, &st) {
            Err(k) => choice += usize::from(k == "engine:mana choice outside an ability"),
            Ok(row) => {
                faces += 1;
                if let Some(&want) = release.get(&l.oracle_id) {
                    // CR 903.4: a two-faced card's identity is both faces'.
                    let mut all: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
                    if l.is_meld_result() {
                        all.extend(halves(l));
                    }
                    let now = identity_of(&all);
                    off_after += usize::from(now != want);
                    // CR 903.4c: reminder text is ignored, so a land whose
                    // only off colours are its basic land types' reminder
                    // text is the release's count, not a compile bug.
                    if now != want {
                        let reminder = basic_type_colours(&l.card.subtypes);
                        assert!(
                            l.card.types.contains(&CardType::Land) && now | reminder == want,
                            "{}: identity {now:05b}, release {want:05b}: not reminder text alone",
                            l.oracle_id
                        );
                    }
                    // The identity before the fix also took every choice's colours.
                    off_before += usize::from(now | choice_bits(&l.card) != want);
                }
                // A face with no room for every twin row (CR 106.7) does without them.
                let full = expected(&l.card, &st, true);
                let want = if full.len() > gx_compile::layout::MAX_ABILITIES {
                    expected(&l.card, &st, false)
                } else {
                    full
                };
                let own_ab = row.abilities.len() - usize::from(row.granted_abilities);
                let got: Vec<(String, String)> = row
                    .tokens
                    .abilities
                    .iter()
                    .zip(&row.effects.abilities)
                    // The granted rows after the card's own carry their own
                    // tables (CR 113.10a; `granted_ability.rs`).
                    .take(own_ab)
                    .map(|(t, e)| {
                        (
                            format!("{t:?}"),
                            format!("{:?}", unrebased(e, &row, own_ab)),
                        )
                    })
                    .collect();
                let aligned = row.tokens.abilities.len() == row.abilities.len()
                    && row.effects.abilities.len() == row.abilities.len()
                    && got == want;
                bad += usize::from(!aligned);
            }
        }
    }
    println!(
        "fx10: faces {faces}, misaligned {bad}, choice refusals {choice}, identity moved {moved}, off the release: before {off_before}, after {off_after}"
    );
    assert!(
        off_after <= off_before,
        "identity got worse against the release"
    );
    // Every face still off is a land with a basic land type whose reminder
    // text names mana (CR 903.4c ignores it; the release counts it), checked
    // face by face above; the count grows as more lands compile.
    assert!(faces > 0, "no face compiled");
    assert_eq!(bad, 0, "faces whose row tables are not their ability's");
}

/// An effect table as `effects::rows` numbers its grant parts: before
/// `layout::compile` rebases them past the card's own triggers and abilities.
fn unrebased(
    t: &gx_compile::effects::Table,
    row: &gx_compile::layout::Row,
    own_ab: usize,
) -> gx_compile::effects::Table {
    use gx_compile::statics::Op;
    let mut t = t.clone();
    for p in t.iter_mut().flatten() {
        match &mut p.op {
            Op::GrantTrigger(k) => *k -= row.own_triggers,
            Op::GrantActivated(k) => *k -= own_ab as u8,
            Op::GrantStatic(k) | Op::SeatStatic(k, _) => {
                *k -= (row.statics.len() - usize::from(row.granted_statics)) as u8;
            }
            _ => {}
        }
    }
    t
}

/// The WUBRG bits of the basic land types in `subtypes` (CR 305.6): the
/// colours a basic land type's reminder text names.
fn basic_type_colours(subtypes: &[String]) -> u8 {
    subtypes.iter().fold(0, |b, t| {
        b | match t.as_str() {
            "Plains" => 1,
            "Island" => 2,
            "Swamp" => 4,
            "Mountain" => 8,
            "Forest" => 16,
            _ => 0,
        }
    })
}

/// Every melded card of the pool (CR 701.42a, 712.1) has the colours of its colour indicator (CR
/// 204.2), colourless with none, and the colour identity the release gives: its own colours and
/// symbols, with its two halves' (CR 903.4).
#[test]
fn a_melded_card_has_its_indicator_colours_and_its_identity() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let release = rel.color_identities().expect("the source decodes");
    let st = Subtypes::default();
    let melded: Vec<_> = cards.iter().filter(|l| l.is_meld_result()).collect();
    assert!(!melded.is_empty(), "the pool holds melded cards");
    for l in melded {
        let row = compile(&l.card, &st).unwrap_or_else(|e| panic!("{}: {e}", l.oracle_id));
        let indicator = l.card.abilities.iter().find_map(|a| match a {
            Ability::ColourIndicator(b) => Some(*b),
            _ => None,
        });
        assert_eq!(row.colours & 0x1F, indicator.unwrap_or(0), "{}: colours", l.oracle_id);
        let mut all: Vec<&Card> = vec![&l.card];
        all.extend(
            cards
                .iter()
                .filter(|h| h.meld.as_ref().is_some_and(|(_, r)| *r == l.name))
                .map(|h| &h.card),
        );
        assert_eq!(identity_of(&all), release[&l.oracle_id], "{}: identity", l.oracle_id);
        // With no indicator the identity is the halves' alone.
        if indicator.is_none() {
            assert_eq!(identity(&l.card), 0, "{}: no symbol of its own", l.oracle_id);
        }
    }
}

/// Every lowered card has the release's colour identity, whether its programs compile or not (CR
/// 903.4): every symbol the card prints counts, inside a choice of costs, a delayed trigger or an
/// ability it grants too (#6721), and counted mana in any combination of colours prints none (#6722).
#[test]
fn every_lowered_card_has_the_release_identity() {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let release = rel.color_identities().expect("the source decodes");
    let mut seen = 0;
    let mut wrong = Vec::new();
    for l in cards.iter().filter(|l| !l.is_meld_result()) {
        let Some(&want) = release.get(&l.oracle_id) else {
            continue;
        };
        let all: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let got = identity_of(&all);
        seen += 1;
        // CR 903.4c, 903.5d: a land's basic land types are the deck check's own fact, not its
        // identity; the release counts their reminder text.
        let land = l.card.types.contains(&CardType::Land);
        if got != want && !(land && got | basic_type_colours(&l.card.subtypes) == want) {
            wrong.push(format!("{}: identity {got:05b}, release {want:05b}", l.oracle_id));
        }
    }
    assert!(seen > 10_000, "{seen} cards");
    assert!(wrong.is_empty(), "{} of {seen}\n{}", wrong.len(), wrong.join("\n"));
}
