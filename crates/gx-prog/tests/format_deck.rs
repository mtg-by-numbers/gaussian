//! Deck checks over an invented pool (no card data): Commander (CR 903.3 to
//! 903.5f, 702.124), Brawl (903.12c to 903.12e) and constructed (100.2a,
//! 100.4a) decks built by hand pass and fail, and checking allocates nothing.

gx_alloc::install!();

use gx_prog::card::{CardId, CopyLimit, DeckFacts, Identity, Kinds, LandTypes, Pairing};
use gx_prog::format::{
    Deck, DeckError, Entry, FORMATS, Format, FormatId, Legality, LegalityField, Status, check,
};
use gx_prog::table::NameId;

const A: u16 = 0; // legendary creature, W U, partner
const B: u16 = 1; // legendary creature, B, partner
const C: u16 = 2; // partner text 1
const D: u16 = 3; // partner text 2
const E: u16 = 4; // partner with F
const F: u16 = 5; // partner with E
const G: u16 = 6; // choose a Background, R
const H: u16 = 7; // legendary Background enchantment, G
const I: u16 = 8; // Doctor's companion
const J: u16 = 9; // Time Lord Doctor
const K: u16 = 10; // legendary planeswalker, U
const L: u16 = 11; // colourless legendary creature
const PLAINS: u16 = 12;
const ISLAND: u16 = 13;
const SWAMP: u16 = 14;
const MOUNTAIN: u16 = 15;
const FOREST: u16 = 16;
const GROVE: u16 = 17; // nonbasic land with the Forest type, colourless identity
const BANNED: u16 = 18; // banned in Commander
const RESTRICTED: u16 = 19; // restricted in Vintage
const NOT_PAUPER: u16 = 20; // not legal in Pauper
const RED: u16 = 21; // red identity
const FILLER: u16 = 22; // 80 white or colourless spells, 22 to 101
const REPRINT: u16 = 102; // another printing of FILLER's name
const CHOOSER: u16 = 103; // colourless legendary creature that chooses its colour (903.4b)
const POOL: usize = 104;

fn pool() -> [DeckFacts; POOL] {
    let legend = Kinds::LEGENDARY.or(Kinds::CREATURE);
    let mut p = [DeckFacts::new(NameId(0)); POOL];
    for (i, f) in p.iter_mut().enumerate() {
        *f = DeckFacts::new(NameId(i as u32));
        f.legality = Legality::ALL_LEGAL;
        if i >= FILLER as usize {
            f.identity = if i % 2 == 0 {
                Identity::W
            } else {
                Identity::NONE
            };
        }
    }
    let set = |p: &mut [DeckFacts; POOL], c: u16, id: Identity, k: Kinds, pr: Pairing| {
        let f = &mut p[c as usize];
        f.identity = id;
        f.kinds = k;
        f.pairings = [pr, Pairing::None];
    };
    set(
        &mut p,
        A,
        Identity::W.or(Identity::U),
        legend,
        Pairing::Partner,
    );
    set(&mut p, B, Identity::B, legend, Pairing::Partner);
    set(&mut p, C, Identity::W, legend, Pairing::PartnerText(1));
    set(&mut p, D, Identity::U, legend, Pairing::PartnerText(2));
    set(
        &mut p,
        E,
        Identity::W,
        legend,
        Pairing::PartnerWith(NameId(F.into())),
    );
    set(
        &mut p,
        F,
        Identity::U,
        legend,
        Pairing::PartnerWith(NameId(E.into())),
    );
    set(&mut p, G, Identity::R, legend, Pairing::ChooseBackground);
    set(
        &mut p,
        H,
        Identity::G,
        Kinds::LEGENDARY.or(Kinds::BACKGROUND),
        Pairing::None,
    );
    set(&mut p, I, Identity::W, legend, Pairing::DoctorsCompanion);
    set(
        &mut p,
        J,
        Identity::U,
        legend.or(Kinds::TIME_LORD_DOCTOR),
        Pairing::None,
    );
    let pw = Kinds::LEGENDARY.or(Kinds::PLANESWALKER);
    set(&mut p, K, Identity::U, pw, Pairing::None);
    set(&mut p, L, Identity::NONE, legend, Pairing::None);
    let basics = [
        (PLAINS, LandTypes::PLAINS),
        (ISLAND, LandTypes::ISLAND),
        (SWAMP, LandTypes::SWAMP),
        (MOUNTAIN, LandTypes::MOUNTAIN),
        (FOREST, LandTypes::FOREST),
    ];
    for (c, t) in basics {
        let f = &mut p[c as usize];
        f.kinds = Kinds::BASIC;
        f.land_types = t;
        f.produces = t.mana();
    }
    p[GROVE as usize].land_types = LandTypes::FOREST;
    p[GROVE as usize].produces = Identity::G;
    let all = Legality::ALL_LEGAL;
    p[BANNED as usize].legality = all.with(LegalityField::Commander, Status::Banned);
    p[RESTRICTED as usize].legality = all.with(LegalityField::Vintage, Status::Restricted);
    p[NOT_PAUPER as usize].legality = all.with(LegalityField::Pauper, Status::NotLegal);
    p[RED as usize].identity = Identity::R;
    p[REPRINT as usize] = p[FILLER as usize];
    p[CHOOSER as usize].identity = Identity::NONE;
    p[CHOOSER as usize].kinds = legend.or(Kinds::CHOOSES_COLOUR);
    p
}

fn row(id: FormatId) -> &'static Format {
    &FORMATS[id as usize]
}

fn lines(parts: &[(u16, u16)]) -> Vec<Entry> {
    parts
        .iter()
        .map(|&(c, n)| Entry {
            card: CardId(c),
            count: n,
        })
        .collect()
}

/// `n` distinct filler spells, one copy each, from FILLER + `skip`.
fn fillers(n: u16, skip: u16) -> Vec<(u16, u16)> {
    (0..n).map(|i| (FILLER + skip + i, 1)).collect()
}

/// Runs `check` armed; asserts it allocated nothing.
fn run(
    f: FormatId,
    cmdrs: &[u16],
    chosen: Identity,
    main: &[(u16, u16)],
    side: &[(u16, u16)],
) -> Result<(), DeckError> {
    run_pool(&pool(), row(f), cmdrs, chosen, main, side)
}

/// [`run`] over a given pool and row.
fn run_pool(
    p: &[DeckFacts],
    row: &Format,
    cmdrs: &[u16],
    chosen: Identity,
    main: &[(u16, u16)],
    side: &[(u16, u16)],
) -> Result<(), DeckError> {
    let commanders: Vec<CardId> = cmdrs.iter().map(|&c| CardId(c)).collect();
    let (main, sideboard) = (lines(main), lines(side));
    let deck = Deck {
        commanders: &commanders,
        chosen,
        main: &main,
        sideboard: &sideboard,
    };
    let armed = gx_alloc::check::arm();
    let r = check(row, p, &deck);
    assert_eq!(armed.disarm(), 0, "check allocated");
    r
}

/// A 99-card main deck for a W U commander: 60 fillers, 20 Plains, 19 Islands.
fn wu99() -> Vec<(u16, u16)> {
    let mut m = fillers(60, 0);
    m.push((PLAINS, 20));
    m.push((ISLAND, 19));
    m
}

const CMD: FormatId = FormatId::Commander;
const NONE: Identity = Identity::NONE;

#[test]
fn commander_deck_of_100_passes() {
    assert_eq!(run(CMD, &[A], NONE, &wu99(), &[]), Ok(()));
}

#[test]
fn commander_deck_size_is_exact() {
    let mut m = wu99();
    m.push((ISLAND, 1));
    assert_eq!(run(CMD, &[A], NONE, &m, &[]), Err(DeckError::Size(101)));
    let mut m = wu99();
    m.pop();
    m.push((ISLAND, 18));
    assert_eq!(run(CMD, &[A], NONE, &m, &[]), Err(DeckError::Size(99)));
}

/// CR 718.2, 718.2a: Attractions are a deck of their own, ten cards or more with different names.
#[test]
fn attractions_are_a_deck_of_their_own() {
    let mut p = pool();
    for i in 60..80 {
        p[usize::from(FILLER) + i].kinds = Kinds::ATTRACTION;
    }
    let with = |n: u16, k: u16| {
        let mut m = wu99();
        m.extend((0..n).map(|i| (FILLER + 60 + i, k)));
        run_pool(&p, row(CMD), &[A], NONE, &m, &[])
    };
    assert_eq!(with(0, 1), Ok(()));
    assert_eq!(with(10, 1), Ok(()));
    assert_eq!(with(9, 1), Err(DeckError::Attractions(9)));
    assert_eq!(with(5, 2), Err(DeckError::Copies(CardId(FILLER + 60))));
    // One place counts them, and it trusts no number.
    let of = |main: &[(u16, u32)]| {
        let lines = main.iter().map(|&(c, n)| (CardId(c), n));
        gx_prog::format::deck::count(&p, 1, lines)
    };
    let n = of(&[(ISLAND, 99), (FILLER + 60, 15)]).unwrap();
    assert_eq!((n.size, n.attractions), (100, 15));
    assert!(n.fits(100) && !n.fits(99));
    let n = of(&[(ISLAND, 1), (FILLER + 60, u32::MAX), (FILLER + 61, 1)]).unwrap();
    assert_eq!((n.size, n.attractions), (2, u32::MAX));
    assert!(!n.fits(100));
    let n = of(&[(ISLAND, u32::MAX)]).unwrap();
    assert!(!n.fits(100));
}

/// CR 123.2, 123.2a: sticker sheets don't count toward the deck's size; ten or more, all different.
#[test]
fn sticker_sheets_are_ten_different_ones() {
    let mut p = pool();
    for i in 60..80 {
        p[usize::from(FILLER) + i].kinds = Kinds::STICKER_SHEET;
    }
    let with = |n: u16, k: u16| {
        let mut m = wu99();
        m.extend((0..n).map(|i| (FILLER + 60 + i, k)));
        run_pool(&p, row(CMD), &[A], NONE, &m, &[])
    };
    assert_eq!(with(10, 1), Ok(()));
    assert_eq!(with(20, 1), Ok(()));
    assert_eq!(with(9, 1), Err(DeckError::StickerSheets(9)));
    assert_eq!(with(5, 2), Err(DeckError::Copies(CardId(FILLER + 60))));
    let of = |sheets: u32| {
        let lines = [(CardId(ISLAND), 99), (CardId(FILLER + 60), sheets)];
        gx_prog::format::deck::count(&p, 1, lines).unwrap()
    };
    assert_eq!((of(15).size, of(15).sheets), (100, 15));
    assert!(of(15).fits(100) && !of(41).fits(100));
}

#[test]
fn commander_rejects_off_identity_and_names_the_card() {
    let mut m = wu99();
    m[5] = (RED, 1);
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[]),
        Err(DeckError::Identity(CardId(RED)))
    );
}

#[test]
fn commander_chosen_colour_widens_identity() {
    // CHOOSER is colourless; the colour it chooses before the game joins its
    // identity (903.4b).
    let mut m = vec![(RED, 1)];
    m.extend((0..40).map(|i| (FILLER + 1 + 2 * i, 1)));
    m.push((MOUNTAIN, 58));
    assert_eq!(run(CMD, &[CHOOSER], Identity::R, &m, &[]), Ok(()));
    assert_eq!(
        run(CMD, &[CHOOSER], NONE, &m, &[]),
        Err(DeckError::Identity(CardId(RED)))
    );
}

#[test]
fn commander_singleton_merges_printings() {
    let mut m = wu99();
    m[59] = (REPRINT, 1);
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
    let mut m = wu99();
    m[0] = (FILLER, 2);
    m.pop();
    m.push((ISLAND, 18));
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
}

#[test]
fn commander_has_no_sideboard() {
    let mut m = wu99();
    m.pop();
    m.push((ISLAND, 19));
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[(FILLER + 70, 1)]),
        Err(DeckError::Sideboard(1))
    );
}

#[test]
fn commander_basic_land_types_follow_identity() {
    let mut m = wu99();
    m[7] = (GROVE, 1);
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[]),
        Err(DeckError::LandIdentity(CardId(GROVE)))
    );
    let mut m = wu99();
    m[60] = (PLAINS, 19);
    m.push((FOREST, 1));
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[]),
        Err(DeckError::LandIdentity(CardId(FOREST)))
    );
}

#[test]
fn commander_banned_card_fails() {
    let mut m = wu99();
    m[3] = (BANNED, 1);
    assert_eq!(
        run(CMD, &[A], NONE, &m, &[]),
        Err(DeckError::Banned(CardId(BANNED)))
    );
}

/// 98 cards for two commanders.
fn main98() -> Vec<(u16, u16)> {
    let mut m = fillers(60, 0);
    m.push((PLAINS, 19));
    m.push((ISLAND, 19));
    m
}

#[test]
fn partner_pairs() {
    assert_eq!(run(CMD, &[A, B], NONE, &main98(), &[]), Ok(()));
    assert_eq!(run(CMD, &[E, F], NONE, &main98(), &[]), Ok(()));
    assert_eq!(
        run(CMD, &[A, C], NONE, &main98(), &[]),
        Err(DeckError::Pairing(CardId(C)))
    );
    assert_eq!(
        run(CMD, &[C, D], NONE, &main98(), &[]),
        Err(DeckError::Pairing(CardId(D)))
    );
    assert_eq!(
        run(CMD, &[E, A], NONE, &main98(), &[]),
        Err(DeckError::Pairing(CardId(A)))
    );
    assert_eq!(run(CMD, &[I, J], NONE, &main98(), &[]), Ok(()));
    assert_eq!(run(CMD, &[J, I], NONE, &main98(), &[]), Ok(()));
    assert_eq!(
        run(CMD, &[A, B, C], NONE, &main98(), &[]),
        Err(DeckError::CommanderCount(3))
    );
    assert_eq!(
        run(CMD, &[], NONE, &wu99(), &[]),
        Err(DeckError::CommanderCount(0))
    );
}

#[test]
fn background_pairs_only_with_choose_a_background() {
    // G (R) + H (G): white and blue cards leave the identity, so build an R G deck.
    let mut m: Vec<(u16, u16)> = (0..58).map(|i| (FILLER + 1 + 2 * (i % 40), 1)).collect();
    m.truncate(40);
    m.push((MOUNTAIN, 29));
    m.push((FOREST, 29));
    assert_eq!(run(CMD, &[G, H], NONE, &m, &[]), Ok(()));
    assert_eq!(
        run(CMD, &[H], NONE, &m, &[]),
        Err(DeckError::NotCommander(CardId(H)))
    );
    assert_eq!(
        run(CMD, &[A, H], NONE, &main98(), &[]),
        Err(DeckError::NotCommander(CardId(H)))
    );
}

#[test]
fn brawl_allows_a_planeswalker_commander_and_60_cards() {
    let mut m = fillers(30, 0);
    m.push((ISLAND, 29));
    // K is mono-blue: white fillers are off identity.
    assert_eq!(
        run(FormatId::Brawl, &[K], NONE, &m, &[]),
        Err(DeckError::Identity(CardId(FILLER)))
    );
    let mut m: Vec<(u16, u16)> = (0..30).map(|i| (FILLER + 1 + 2 * i, 1)).collect();
    m.push((ISLAND, 29));
    assert_eq!(run(FormatId::Brawl, &[K], NONE, &m, &[]), Ok(()));
    assert_eq!(
        run(CMD, &[K], NONE, &m, &[]),
        Err(DeckError::NotCommander(CardId(K)))
    );
}

#[test]
fn brawl_colourless_commander_takes_basics_of_one_type() {
    let colourless: Vec<(u16, u16)> = (0..30).map(|i| (FILLER + 1 + 2 * i, 1)).collect();
    let mut m = colourless.clone();
    m.push((MOUNTAIN, 29));
    assert_eq!(run(FormatId::Brawl, &[L], NONE, &m, &[]), Ok(()));
    let mut m = colourless.clone();
    m.push((MOUNTAIN, 28));
    m.push((FOREST, 1));
    assert_eq!(
        run(FormatId::Brawl, &[L], NONE, &m, &[]),
        Err(DeckError::LandIdentity(CardId(FOREST)))
    );
    // Commander has no such exception (903.5d).
    let mut m: Vec<(u16, u16)> = (0..60).map(|i| (FILLER + 1 + (2 * i) % 80, 1)).collect();
    m.truncate(40);
    m.push((MOUNTAIN, 59));
    assert_eq!(
        run(CMD, &[L], NONE, &m, &[]),
        Err(DeckError::LandIdentity(CardId(MOUNTAIN)))
    );
}

#[test]
fn constructed_copies_size_and_sideboard() {
    let lg = FormatId::Legacy;
    let mut m = fillers(52, 1);
    m.push((FILLER, 4));
    m.push((ISLAND, 4));
    assert_eq!(run(lg, &[], NONE, &m, &[]), Ok(()));
    assert_eq!(run(lg, &[], NONE, &m, &[(PLAINS, 15)]), Ok(()));
    assert_eq!(
        run(lg, &[], NONE, &m, &[(PLAINS, 16)]),
        Err(DeckError::Sideboard(16))
    );
    assert_eq!(
        run(lg, &[], NONE, &m, &[(REPRINT, 1)]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
    assert_eq!(
        run(lg, &[A], NONE, &m, &[]),
        Err(DeckError::CommanderCount(1))
    );
    let mut five = m.clone();
    five[52] = (FILLER, 5);
    five.pop();
    five.push((ISLAND, 3));
    assert_eq!(
        run(lg, &[], NONE, &five, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
    let mut short = m.clone();
    short.pop();
    short.push((ISLAND, 3));
    assert_eq!(run(lg, &[], NONE, &short, &[]), Err(DeckError::Size(59)));
    assert_eq!(run(lg, &[], NONE, &[(PLAINS, 200)], &[]), Ok(()));
}

#[test]
fn vintage_restricted_and_pauper_legality() {
    let mut m = fillers(55, 0);
    m.push((RESTRICTED, 1));
    m.push((ISLAND, 4));
    assert_eq!(run(FormatId::Vintage, &[], NONE, &m, &[]), Ok(()));
    assert_eq!(
        run(FormatId::Vintage, &[], NONE, &m, &[(RESTRICTED, 1)]),
        Err(DeckError::Copies(CardId(RESTRICTED)))
    );
    assert_eq!(
        run(FormatId::Legacy, &[], NONE, &m, &[(RESTRICTED, 3)]),
        Ok(())
    );
    m[0] = (NOT_PAUPER, 1);
    assert_eq!(
        run(FormatId::Pauper, &[], NONE, &m, &[]),
        Err(DeckError::NotLegal(CardId(NOT_PAUPER)))
    );
    assert_eq!(run(FormatId::Modern, &[], NONE, &m, &[]), Ok(()));
}

#[test]
fn unknown_card_is_refused() {
    assert_eq!(
        run(FormatId::Standard, &[], NONE, &[(POOL as u16, 60)], &[]),
        Err(DeckError::UnknownCard(CardId(POOL as u16)))
    );
}

#[test]
fn legality_word_fields_round_trip() {
    let armed = gx_alloc::check::arm();
    for (field, _) in gx_prog::format::FIELDS {
        for s in [
            Status::NotLegal,
            Status::Legal,
            Status::Restricted,
            Status::Banned,
        ] {
            let w = Legality::ALL_LEGAL.with(field, s);
            assert_eq!(w.get(field), s);
            for (other, _) in gx_prog::format::FIELDS {
                if other != field {
                    assert_eq!(w.get(other), Status::Legal);
                }
            }
        }
    }
    assert_eq!(
        Legality::ALL_LEGAL.get(LegalityField::Spare),
        Status::NotLegal
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.4b: a chosen colour needs a commander whose ability chooses it, one
/// colour each; a commander without one cannot widen its identity (review F7).
#[test]
fn chosen_colour_needs_a_choosing_commander() {
    let mut m = vec![(RED, 1)];
    m.extend((0..40).map(|i| (FILLER + 1 + 2 * i, 1)));
    m.push((MOUNTAIN, 58));
    assert_eq!(
        run(CMD, &[L], Identity::R, &m, &[]),
        Err(DeckError::Chosen(Identity::R))
    );
    let two = Identity::R.or(Identity::G);
    assert_eq!(
        run(CMD, &[CHOOSER], two, &m, &[]),
        Err(DeckError::Chosen(two))
    );
    assert_eq!(
        run(FormatId::Legacy, &[], Identity::R, &fillers(60, 0), &[]),
        Err(DeckError::Chosen(Identity::R))
    );
    // Bits past WUBRG never reach a set (the signature's colourless bit 5).
    assert_eq!(Identity::from_bits(0xFF), Identity::ALL);
    assert_eq!(Identity::from_bits(0x20), Identity::NONE);
}

/// An R commander with "choose a Background" and an R G deck of 98.
fn rg98() -> Vec<(u16, u16)> {
    let mut m: Vec<(u16, u16)> = (0..40).map(|i| (FILLER + 1 + 2 * i, 1)).collect();
    m.push((MOUNTAIN, 29));
    m.push((FOREST, 29));
    m
}

/// CR 702.124k: the second card must be a legendary Background enchantment
/// card, and nothing requires it to lack a partner ability (review F2).
#[test]
fn background_must_be_legendary_and_may_carry_partner() {
    let mut p = pool();
    p[usize::from(H)].kinds = Kinds::BACKGROUND;
    assert_eq!(
        run_pool(&p, row(CMD), &[G, H], NONE, &rg98(), &[]),
        Err(DeckError::NotCommander(CardId(H)))
    );
    let mut p = pool();
    p[usize::from(H)].pairings = [Pairing::Partner, Pairing::None];
    assert_eq!(run_pool(&p, row(CMD), &[G, H], NONE, &rg98(), &[]), Ok(()));
    assert_eq!(run_pool(&p, row(CMD), &[H, G], NONE, &rg98(), &[]), Ok(()));
}

/// CR 702.124g: a card with two partner abilities pairs through either one.
/// CR 702.124m: the Doctor's companion is itself a legendary creature card.
#[test]
fn two_partner_abilities_and_doctors_companion_kinds() {
    let mut p = pool();
    p[usize::from(C)].pairings = [Pairing::PartnerText(1), Pairing::Partner];
    let mut m = fillers(60, 0);
    m.push((PLAINS, 19));
    m.push((ISLAND, 19));
    assert_eq!(run_pool(&p, row(CMD), &[A, C], NONE, &m, &[]), Ok(()));
    assert_eq!(
        run_pool(&p, row(CMD), &[C, D], NONE, &m, &[]),
        Err(DeckError::Pairing(CardId(D)))
    );
    let mut p = pool();
    p[usize::from(I)].kinds = Kinds::CAN_BE_COMMANDER;
    assert_eq!(
        run_pool(&p, row(CMD), &[I, J], NONE, &m, &[]),
        Err(DeckError::Pairing(CardId(J)))
    );
}

/// Review F3: totals saturate instead of wrapping. 65537 lines of 65535 plus
/// 100 would wrap to 99, and one commander to exactly 100.
#[test]
fn sizes_and_copies_saturate_instead_of_wrapping() {
    let mut m: Vec<(u16, u16)> = vec![(PLAINS, u16::MAX); 65537];
    m.push((PLAINS, 100));
    assert_eq!(
        run(CMD, &[L], NONE, &m, &[]),
        Err(DeckError::Size(u32::MAX))
    );
    // Legacy has no maximum, so the copy count is what would wrap (to 4).
    let mut m: Vec<(u16, u16)> = vec![(FILLER, u16::MAX); 65537];
    m.push((FILLER, 5));
    assert_eq!(
        run(FormatId::Legacy, &[], NONE, &m, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
    // 256 commanders is reported as 256, not truncated to 0.
    let many = vec![A; 256];
    assert_eq!(
        run(CMD, &many, NONE, &[], &[]),
        Err(DeckError::CommanderCount(256))
    );
}

/// Review F4, CR 702.124g: no row can allow a third commander; a row allows
/// one, or two with partners.
#[test]
fn no_row_allows_more_than_two_commanders() {
    for f in &FORMATS {
        if let Some(c) = f.commander {
            assert!(c.max() <= 2, "{}", f.name);
        }
    }
    let mut solo = *row(CMD);
    let mut rule = solo.commander.expect("commander row");
    rule.partners = false;
    solo.commander = Some(rule);
    assert_eq!(
        run_pool(&pool(), &solo, &[A, B], NONE, &main98(), &[]),
        Err(DeckError::CommanderCount(2))
    );
    assert_eq!(
        run(CMD, &[A, B, L], NONE, &fillers(60, 0), &[]),
        Err(DeckError::CommanderCount(3))
    );
}

/// Review F5, CR 305.6 and 903.5d: a basic land type adds its mana even when
/// `produces` leaves it out; land type bits past Forest never reach a set.
#[test]
fn land_types_add_their_intrinsic_mana() {
    let mut p = pool();
    p[usize::from(GROVE)].produces = Identity::NONE;
    let mut m = wu99();
    m[7] = (GROVE, 1);
    assert_eq!(
        run_pool(&p, row(CMD), &[A], NONE, &m, &[]),
        Err(DeckError::LandIdentity(CardId(GROVE)))
    );
    let wide = LandTypes::from_bits(LandTypes::MOUNTAIN.bits() | 0xE0);
    assert_eq!(wide, LandTypes::MOUNTAIN);
    assert_eq!(wide.mana(), Identity::R);
}

/// Review F6: every line's legality is checked before any copy count, in the
/// documented order.
#[test]
fn legality_fails_before_copies() {
    let mut m = vec![(FILLER, 5), (NOT_PAUPER, 1)];
    m.extend(fillers(54, 1));
    assert_eq!(
        run(FormatId::Pauper, &[], NONE, &m, &[]),
        Err(DeckError::NotLegal(CardId(NOT_PAUPER)))
    );
}

/// Review F6: a restricted basic land is limited to one; only a plain legal
/// basic is exempt from copy limits.
#[test]
fn restricted_basic_land_is_limited_to_one() {
    let mut p = pool();
    let f = &mut p[usize::from(ISLAND)];
    f.legality = f.legality.with(LegalityField::Vintage, Status::Restricted);
    let mut m = fillers(58, 0);
    m.push((ISLAND, 2));
    assert_eq!(
        run_pool(&p, row(FormatId::Vintage), &[], NONE, &m, &[]),
        Err(DeckError::Copies(CardId(ISLAND)))
    );
    assert_eq!(
        run_pool(&p, row(FormatId::Legacy), &[], NONE, &m, &[]),
        Ok(())
    );
}

/// Review F6: a line with no copies puts no card in the deck, so it fails no
/// check, and it does not hide a later line of the same name.
#[test]
fn zero_count_lines_hold_no_card() {
    let mut m: Vec<(u16, u16)> = (0..30).map(|i| (FILLER + 1 + 2 * i, 1)).collect();
    m.push((MOUNTAIN, 29));
    m.push((FOREST, 0));
    m.push((BANNED, 0));
    m.push((RED, 0));
    assert_eq!(run(FormatId::Brawl, &[L], NONE, &m, &[]), Ok(()));
    let mut m = vec![(FILLER, 0), (FILLER, 5)];
    m.extend(fillers(55, 1));
    assert_eq!(
        run(FormatId::Legacy, &[], NONE, &m, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
}

/// Review F1: a field is one of the eight, so every shift stays in the word.
#[test]
fn legality_field_index_is_checked() {
    for i in 0..=7u8 {
        let f = LegalityField::from_index(i).expect("field");
        assert_eq!(f.index(), i);
        assert!(f.shift() < 16);
    }
    for i in 8..=u8::MAX {
        assert_eq!(LegalityField::from_index(i), None);
    }
}

/// W3-6, CR 100.2a and 903.5b: a card whose own text lets a deck have any
/// number of copies is not held to the row's limit, and a card that states
/// its own number is held to that number instead.
#[test]
fn a_card_may_set_its_own_copy_limit() {
    // A (W U) plus 99: 60 fillers, FILLER's copies, Plains to fill.
    let deck = |copies: &[(u16, u16)]| {
        let mut m = fillers(60, 1);
        m.extend_from_slice(copies);
        let n: u16 = copies.iter().map(|&(_, c)| c).sum();
        m.push((PLAINS, 39 - n));
        m
    };
    let thirty = deck(&[(FILLER, 30)]);
    assert_eq!(
        run(CMD, &[A], NONE, &thirty, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
    let mut p = pool();
    p[usize::from(FILLER)].copy_limit = CopyLimit::Any;
    p[usize::from(REPRINT)].copy_limit = CopyLimit::Any;
    assert_eq!(run_pool(&p, row(CMD), &[A], NONE, &thirty, &[]), Ok(()));
    let mut p = pool();
    p[usize::from(FILLER)].copy_limit = CopyLimit::UpTo(7);
    p[usize::from(REPRINT)].copy_limit = CopyLimit::UpTo(7);
    let seven = deck(&[(FILLER, 7)]);
    assert_eq!(run_pool(&p, row(CMD), &[A], NONE, &seven, &[]), Ok(()));
    let eight = deck(&[(FILLER, 6), (REPRINT, 2)]);
    assert_eq!(
        run_pool(&p, row(CMD), &[A], NONE, &eight, &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
    // A restriction still holds the card to one.
    let f = &mut p[usize::from(FILLER)];
    f.legality = f
        .legality
        .with(LegalityField::Commander, Status::Restricted);
    assert_eq!(
        run_pool(&p, row(CMD), &[A], NONE, &deck(&[(FILLER, 2)]), &[]),
        Err(DeckError::Copies(CardId(FILLER)))
    );
}
