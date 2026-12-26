//! `gx-front::lower::cmdr`: the cmdr lowering family: mana of a commander's colour identity and the commander as an object state (CR 903.4, 903.4f).
//!
//! [`mana`] lowers "one mana of any colour in your commander's colour
//! identity" (CR 903.4, 903.4f) to an `AddManaChoice` over all five colours
//! limited by identity; the compile makes one ability per colour, each
//! carrying its bit, and the engine lists it only while its controller's
//! identity has the bit. [`state`] lowers the commander's object state
//! ("a commander", CR 903.3) to `Filter::Commander`, the leaf the compile
//! makes one residual atom on the commander marker; a "commander you own"
//! arrives as the conjunction of this leaf and `OwnedBy`, so it needs no
//! lowering of its own (903.3d). Not lowered, refused by name:
//! `ManaProduction::CouldProduce` (CR 106.7).
//! [`deck_rule`] lowers the partner abilities (CR 702.124a): partner, the
//! four "partner—[text]" abilities, choose a Background and Doctor's
//! companion, each to its `Keyword`; `gx-compile::layout` writes the deck
//! check's pairing from it. It lowers "can be your commander" (CR 903.3a)
//! to `Ability::CanBeCommander`, which the deck check's kinds read, and "any number of" and "up to N" copies (CR 113.6n) to `Ability::DeckCopies`. `PartnerKind::With` lowers to
//! `Keyword::PartnerWith` carrying the printed name (CR 702.124j), and
//! [`deck_abilities`] adds the second ability that rule names: the entry
//! trigger by which a target player may search for the named card. The compile
//! resolves the keyword against the deck's name table and the search's name
//! through the program's pair (`Program::meld_pair`). Refused by name:
//! `PartnerKind::NamedGroup`, and every other `DeckRule`.
//! `PlayerNumber::CommanderColorIdentity` is the arith family's, which lowers
//! it as the number of colours an identity life cost pays (`Expr::IdentityColours`,
//! CR 903.4, 903.4f, `super::arith`).
//! Bumps [`VERSION`] (only its own: the cache key hashes every family's,
//! `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Destination, Effect, Mana, Players, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::keyword::{Keyword, partner_text};
use gx_ir::library::{Chosen, Dest, Library};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "ManaProduction::CommanderIdentity",
    "ObjectState::Commander",
    "Ability::DeckRule",
    "DeckRule::Partner",
    "DeckRule::ChooseBackground",
    "DeckRule::DoctorsCompanion",
    "DeckRule::CanBeCommander",
    "DeckRule::AnyNumberOfCopies",
    "DeckRule::UpToCopies",
    "PartnerKind::Any",
    "PartnerKind::CharacterSelect",
    "PartnerKind::FatherAndSon",
    "PartnerKind::FriendsForever",
    "PartnerKind::Survivors",
    "PartnerKind::With",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cmdr/7";

/// The effect a `ManaProduction` `m` that no other arm takes lowers to, or
/// `None` for today's `ManaProduction::` refusal (`super::ability`,
/// `add_mana`).
pub fn mana(m: &Value) -> Option<Result<Effect, Refusal>> {
    (m.str() == Some("CommanderIdentity")).then(|| {
        Ok(Effect::AddManaChoice {
            colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
            amount: 1,
            identity: true,
        })
    })
}

/// The filter an `ObjectFilter::State` atom `v` lowers to, or `None` for
/// today's `ObjectFilter::State` refusal (`super::filter::filter`): the
/// commander (CR 903.3), and nothing else, so every other state (`Tapped`,
/// `Kicked`, which the flow family owns, CR 702.33f) keeps its refusal.
pub fn state(v: &Value) -> Option<Result<Filter, Refusal>> {
    (v.get("args").and_then(Value::str) == Some("Commander")).then_some(Ok(Filter::Commander))
}

/// The ability a printed `DeckRule` ability `a` (through its presentation
/// wrapper) lowers to, or `None` when `a` is not a `DeckRule`: a partner
/// keyword (CR 702.124a), or "can be your commander" (CR 903.3a).
pub fn deck_rule(a: &Value) -> Option<Result<Ability, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("DeckRule") {
        return None;
    }
    let r = args(a);
    if r.str() == Some("CanBeCommander") {
        return Some(Ok(Ability::CanBeCommander));
    }
    if r.str() == Some("AnyNumberOfCopies") {
        return Some(Ok(Ability::DeckCopies(None)));
    }
    if let Some(n) = r.get("UpToCopies") {
        return Some(match n.get("args").and_then(Value::int).map(u8::try_from) {
            Some(Ok(n)) if n >= 1 => Ok(Ability::DeckCopies(Some(n))),
            _ => Err("DeckRule::UpToCopies".to_owned()),
        });
    }
    Some(deck_keyword(r).map(Ability::Keyword))
}

/// [`deck_rule`]'s abilities: the keyword, and for a "partner with" ability the
/// entry trigger it stands for (CR 702.124j): the target player searches for the
/// named card, puts it into their hand and shuffles.
pub fn deck_abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    Some(deck_rule(a)?.map(|ab| match ab {
        Ability::Keyword(Keyword::PartnerWith(ref n)) => {
            let search = partner_search(n);
            vec![ab, search]
        }
        other => vec![other],
    }))
}

/// The entry trigger of "partner with `name`" (CR 702.124j). The search finds
/// at most one card, and may find none (CR 701.23b). The target player "may
/// search": a no leaves the library as it is, with no shuffle (CR 608.2d).
fn partner_search(name: &str) -> Ability {
    let who = PlayerRef::Target(0);
    // Wrong compile (scenario mutant, CR 702.124j): any card qualifies.
    let filter = if crate::toggle::on("partner-with-search-any-card") {
        Filter::Any
    } else {
        Filter::Named(name.to_owned())
    };
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Player,
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![Effect::MayBy(
                who,
                vec![
                    Effect::Library(Box::new(Library::Search {
                        searcher: who,
                        owner: who,
                        filter,
                        max: 1,
                        exact: false,
                        into: 0,
                    })),
                    Effect::Library(Box::new(Library::RevealFound(0))),
                    Effect::Library(Box::new(Library::Put {
                        from: Chosen::Selected(0),
                        to: Dest::Zone(Destination::Hand),
                        tapped: false,
                        controller: who,
                    })),
                    Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(who)))),
                ],
            )],
            ..Default::default()
        },
    }
}

fn deck_keyword(r: &Value) -> Result<Keyword, Refusal> {
    match r.str() {
        Some("ChooseBackground") => return Ok(Keyword::ChooseBackground),
        Some("DoctorsCompanion") => return Ok(Keyword::DoctorsCompanion),
        Some(other) => return Err(format!("DeckRule::{other}")),
        None => {}
    }
    let Some(p) = r.get("Partner") else {
        let name = r
            .obj()
            .and_then(|o| o.first())
            .map_or("?", |(k, _)| k.as_str());
        return Err(format!("DeckRule::{name}"));
    };
    let text = match p.str() {
        Some("Any") => return Ok(Keyword::Partner),
        Some("CharacterSelect") => partner_text::CHARACTER_SELECT,
        Some("FatherAndSon") => partner_text::FATHER_AND_SON,
        Some("FriendsForever") => partner_text::FRIENDS_FOREVER,
        Some("Survivors") => partner_text::SURVIVORS,
        Some(other) => return Err(format!("PartnerKind::{other}")),
        None => {
            if let Some(n) = p.get("With").and_then(Value::str) {
                return Ok(Keyword::PartnerWith(n.to_owned()));
            }
            let name = p
                .obj()
                .and_then(|o| o.first())
                .map_or("?", |(k, _)| k.as_str());
            return Err(format!("PartnerKind::{name}"));
        }
    };
    Ok(Keyword::PartnerText(text))
}
