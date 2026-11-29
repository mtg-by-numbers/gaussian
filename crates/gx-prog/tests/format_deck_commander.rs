//! Commander deck checks over a small invented pool (no card data): the
//! commander's own deck-construction ability (CR 903.5e), the singleton
//! exceptions (903.5b), commander eligibility (903.3, 903.3a) and size
//! (903.5a). Checking allocates nothing.

gx_alloc::install!();

use gx_prog::card::{CardId, CommanderBuild, CopyLimit, DeckFacts, Identity, Kinds};
use gx_prog::format::{Deck, DeckError, Entry, FORMATS, FormatId, Legality, check};
use gx_prog::table::NameId;

const LEGEND: u16 = 0; // legendary creature, W
const BUILDER: u16 = 1; // legendary creature, W; as commander: any number of creature cards
const PLAIN: u16 = 2; // a creature, not legendary, W
const CAN_LEAD: u16 = 3; // a noncreature card that "can be your commander", W
const ANY: u16 = 4; // a creature, W, its own text: any number of copies
const BEAR: u16 = 5; // a creature, W
const PLAINS: u16 = 6; // basic land
const FILLER: u16 = 7; // 100 white noncreature spells, 7 to 106
const POOL: usize = 107;

fn pool() -> Vec<DeckFacts> {
    let legend = Kinds::LEGENDARY.or(Kinds::CREATURE);
    (0..POOL)
        .map(|i| {
            let mut f = DeckFacts::new(NameId(i as u32));
            f.legality = Legality::ALL_LEGAL;
            f.identity = Identity::W;
            f.kinds = match i as u16 {
                LEGEND | BUILDER => legend,
                PLAIN | ANY | BEAR => Kinds::CREATURE,
                CAN_LEAD => Kinds::CAN_BE_COMMANDER,
                PLAINS => Kinds::BASIC,
                _ => Kinds(0),
            };
            if i as u16 == BUILDER {
                f.as_commander = CommanderBuild::Copies {
                    kinds: Kinds::CREATURE,
                    limit: CopyLimit::Any,
                };
            }
            if i as u16 == ANY {
                f.copy_limit = CopyLimit::Any;
            }
            if i as u16 == PLAINS {
                f.identity = Identity::NONE;
            }
            f
        })
        .collect()
}

fn run(cmdrs: &[u16], main: &[(u16, u16)]) -> Result<(), DeckError> {
    let p = pool();
    let commanders: Vec<CardId> = cmdrs.iter().map(|&c| CardId(c)).collect();
    let main: Vec<Entry> = main
        .iter()
        .map(|&(c, n)| Entry {
            card: CardId(c),
            count: n,
        })
        .collect();
    let deck = Deck {
        commanders: &commanders,
        chosen: Identity::NONE,
        main: &main,
        sideboard: &[],
    };
    let armed = gx_alloc::check::arm();
    let r = check(&FORMATS[FormatId::Commander as usize], &p, &deck);
    assert_eq!(armed.disarm(), 0, "check allocated");
    r
}

/// 99 cards: `extra` then fillers.
fn deck(extra: &[(u16, u16)]) -> Vec<(u16, u16)> {
    let n: u16 = extra.iter().map(|e| e.1).sum();
    let mut m = extra.to_vec();
    m.extend((0..99 - n).map(|i| (FILLER + i, 1)));
    m
}

/// CR 903.5e: a commander's own deck-construction ability lets the deck hold
/// any number of creature cards of one name.
#[test]
fn commanders_own_ability_lifts_the_copy_limit() {
    assert_eq!(run(&[BUILDER], &deck(&[(BEAR, 10)])), Ok(()));
}

/// CR 903.5e: the same card in the 99 changes nothing; the limit stays one.
#[test]
fn the_ability_does_nothing_from_the_deck() {
    assert_eq!(
        run(&[LEGEND], &deck(&[(BUILDER, 1), (BEAR, 2)])),
        Err(DeckError::Copies(CardId(BEAR)))
    );
}

/// CR 903.5e: the ability covers only the kinds it names.
#[test]
fn the_ability_covers_only_its_kinds() {
    assert_eq!(
        run(&[BUILDER], &deck(&[(FILLER + 98, 2)])),
        Err(DeckError::Copies(CardId(FILLER + 98)))
    );
}

/// CR 903.5b: basics and a card whose own text says any number are exempt
/// from singleton; any other card is one copy.
#[test]
fn singleton_exempts_basics_and_any_number_cards() {
    assert_eq!(run(&[LEGEND], &deck(&[(PLAINS, 30), (ANY, 20)])), Ok(()));
    assert_eq!(
        run(&[LEGEND], &deck(&[(BEAR, 2)])),
        Err(DeckError::Copies(CardId(BEAR)))
    );
}

/// CR 903.3: a creature that is not legendary cannot be the commander; a
/// card with "can be your commander" can (903.3a).
#[test]
fn commander_must_be_a_legendary_creature_or_say_it_can() {
    assert_eq!(
        run(&[PLAIN], &deck(&[])),
        Err(DeckError::NotCommander(CardId(PLAIN)))
    );
    assert_eq!(run(&[CAN_LEAD], &deck(&[])), Ok(()));
}

/// CR 903.5a: exactly 100 with the commander; 99 or 101 fail.
#[test]
fn hundred_cards_with_the_commander() {
    let mut short = deck(&[]);
    short.pop();
    assert_eq!(run(&[LEGEND], &short), Err(DeckError::Size(99)));
    let mut long = deck(&[]);
    long.push((PLAINS, 1));
    assert_eq!(run(&[LEGEND], &long), Err(DeckError::Size(101)));
}
