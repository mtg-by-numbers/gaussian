//! `gx-compile::tokens`: the token faces a card's routines create (CR
//! 111.3, 111.4).
//!
//! Each token-making effect names a [`TokenFace`]; [`rows`] compiles each
//! face as a card through the card path ([`crate::layout::compile`]: a
//! token's abilities compile exactly as a card's, or the card refuses), and
//! lists them per routine in effect order, the order of the `CREATE_TOKEN`
//! placeholders `crate::routine` writes (the immediate `#J`, J the index here). The program numbers each distinct
//! face once (deduplicated per program by [`TokenFace`] and its tapped bit) and puts its card
//! id in place of the placeholder. A face's colours are the recipe's (CR
//! 105.2, 202.2: a token has no mana cost, CR 111.3), its mana value 0 and
//! its name its subtypes plus "Token" (CR 111.4, [`TokenFace::name`]).
//!
//! A transforming token's other face ([`TokenFace::back`], CR 111.10i) is
//! compiled too ([`Face::back`]).
//!
//! An emblem (CR 114.1) is a face of its own kind ([`Face::emblem`]), listed
//! in the same order by its `CREATE_EMBLEM #J` placeholder.
//!
//! A token or an emblem whose own ability makes tokens (CR 111.3, 114.4) has
//! faces of its own in its row's [`Rows`], as a card has; the program links
//! them after the faces that name them (`gx-bench` `real::tokens`).
//!
//! Refusals: `engine:token back face` (a back with a back) and `engine:token
//! ability` (a token ability the card path refuses).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::{Ability, DrawnInstead, Repl};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::keyword::Keyword;
use gx_ir::shield::{BodyAct, BodyStep};
use gx_ir::tokens::TokenFace;
use gx_ir::value::Value;

use crate::filter::{Refusal, Subtypes};
use crate::layout::{self, Row};

/// One token face a routine creates: the recipe, its name (CR 111.4) and
/// its compiled row.
#[derive(Clone, Debug)]
pub struct Face {
    /// The recipe, with [`Self::tapped`] the program's deduplication key.
    pub key: TokenFace,
    /// The token enters tapped (CR 111.1, 614.1d): its row's entry carries
    /// the tapped bit, so a tapped and an untapped token of one recipe are
    /// two faces.
    pub tapped: bool,
    /// Its name (CR 111.4).
    pub name: String,
    /// Its row, as a card's.
    pub row: Box<Row>,
    /// The other face of a transforming token (CR 111.10i, 712.1), compiled
    /// as a face of its own: the same object turned over keeps its identity.
    pub back: Option<Box<Face>>,
    /// An emblem's face (CR 114.1), not a token's: it never shares a program
    /// row with a token, and it has no name (CR 114.3), so its name id is 0.
    pub emblem: bool,
}

/// The token faces of one card's routines, each in effect order.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The spell's.
    pub spell: Vec<Face>,
    /// Each activated ability's, in order.
    pub abilities: Vec<Vec<Face>>,
    /// Each triggered ability's, in order.
    pub triggers: Vec<Vec<Face>>,
    /// The token of each `Repl::DiesExileInstead` replacement, in order: the
    /// rider index of its `ReplDef` (CR 614.1a, 111.1).
    pub repl: Vec<Face>,
}

impl Rows {
    /// Whether no routine of the card makes a token.
    pub fn is_empty(&self) -> bool {
        self.spell.is_empty()
            && self.abilities.iter().all(Vec::is_empty)
            && self.triggers.iter().all(Vec::is_empty)
            && self.repl.is_empty()
    }
}

/// The colour bits of a face (02-signature: W U B R G bits 0 to 4,
/// multicoloured bit 6).
fn colours(f: &TokenFace) -> u8 {
    let c = f.colours.iter().fold(0u8, |m, &c| m | 1 << (c as u8));
    if c.count_ones() > 1 { c | 1 << 6 } else { c }
}

/// One face as a card row.
pub fn face(f: &TokenFace, st: &Subtypes) -> Result<Face, Refusal> {
    // CR 111.11: a token named by a card's name is that card, whose row the link gives it: this
    // face's own stays empty. The card must be in the program.
    if f.card_named().is_some_and(|n| named_card(n, st).is_none()) {
        return Err("engine:token named card".to_owned());
    }
    // One back face: a back's own back refuses.
    let back = match &f.back {
        None => None,
        Some(b) if b.back.is_some() => return Err("engine:token back face".into()),
        Some(b) => Some(Box::new(face(b, st)?)),
    };
    let card = Card {
        types: f.types.clone(),
        supertypes: f.supertypes.clone(),
        subtypes: f.subtypes.clone(),
        cost: None,
        pt: f.pt,
        abilities: f.abilities.clone(),
        paragraphs: Vec::new(),
        lights: 0,
        stickers: None,
    };
    let mut row = layout::compile(&card, st).map_err(|e| format!("engine:token ability {e}"))?;
    // A printed devoid keeps the row colourless (CR 702.114a, 604.3), and
    // colours the token sets for itself stay.
    if !f.abilities.contains(&Ability::Keyword(Keyword::Devoid))
        && layout::colours::set_by_itself(&f.abilities).is_none()
    {
        row.colours = colours(f);
    }
    // CR 707.2, 110.5: "tapped" belongs to the making effect, not to the face.
    // Scoped wrong compile: it is the face's own entry, which a copy copies.
    if crate::toggle::on("token-tapped-on-face") {
        row.enter.tapped |= f.tapped;
    } else {
        // Wrong compile (scenario mutant, CR 614.1d): a token made tapped enters untapped.
        row.enter.made_tapped = f.tapped && !crate::toggle::on("tapped-token-enters-untapped");
    }
    Ok(Face {
        key: f.clone(),
        tapped: f.tapped,
        name: f.name(),
        row: Box::new(row),
        back,
        emblem: false,
    })
}

/// An emblem's face (CR 114.1, 114.3): a row of its one ability, with no
/// types, no cost, no size and no name. Only a static, triggered,
/// activated or replacement ability is one (CR 113.6, 114.4).
fn emblem(abilities: &[Ability], st: &Subtypes) -> Result<Face, Refusal> {
    let one = |a: &Ability| {
        matches!(
            a,
            Ability::Activated { .. }
                | Ability::Triggered { .. }
                | Ability::Static(_)
                | Ability::Replacement(_)
        )
    };
    if !abilities.iter().all(one) {
        return Err("engine:emblem ability".into());
    }
    let card = Card {
        types: Vec::new(),
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: None,
        abilities: abilities.to_vec(),
        paragraphs: Vec::new(),
        lights: 0,
        stickers: None,
    };
    let mut row = layout::compile(&card, st).map_err(|e| format!("engine:emblem ability {e}"))?;
    // CR 114.4, 602.2: its activated ability works in the command zone, where the emblem is. A
    // mana ability of an emblem is not marked: what a payment may use is read elsewhere. Nor is one
    // it gives to other objects, which stands behind its own rows and works where they are.
    // Scoped wrong compile (CR 113.6): one it gives works in the command zone too.
    let given = match crate::toggle::on("emblem-given-ability-in-command") {
        true => 0,
        false => usize::from(row.granted_abilities),
    };
    let own = row.abilities.len() - given;
    for a in row.abilities.iter_mut().take(own) {
        if !a.mana {
            a.zone |= crate::cycling::COMMAND;
        }
    }
    let key = TokenFace {
        types: Vec::new(),
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        colours: Vec::new(),
        pt: None,
        abilities: abilities.to_vec(),
        name: None,
        back: None,
        tapped: false,
    };
    Ok(Face {
        key,
        tapped: false,
        name: String::new(),
        row: Box::new(row),
        back: None,
        emblem: true,
    })
}

/// The Ring emblem's face (CR 701.54c, 114.3): a row with no abilities, no
/// types and no name. Its four abilities are the engine's, read from the level
/// of the seat it belongs to (`gx-core::trigger::inherent`), never from this
/// card, so the face holds none: with any other card's id in its place the
/// emblem would have that card's abilities.
fn ring_emblem(st: &Subtypes) -> Result<Face, Refusal> {
    let card = Card {
        types: Vec::new(),
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: None,
        abilities: Vec::new(),
        paragraphs: Vec::new(),
        lights: 0,
        stickers: None,
    };
    let row = layout::compile(&card, st).map_err(|_| "engine:emblem ability".to_owned())?;
    let key = TokenFace {
        types: Vec::new(),
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        colours: Vec::new(),
        pt: None,
        abilities: Vec::new(),
        name: None,
        back: None,
        tapped: false,
    };
    Ok(Face {
        key,
        tapped: false,
        name: String::new(),
        row: Box::new(row),
        back: None,
        emblem: true,
    })
}

/// The faces one body's token-making effects create, in effect order,
/// nested ones included ([`crate::walk::all`]; a count of 0 makes none and
/// has no placeholder).
pub(crate) fn body(b: &Body, st: &Subtypes) -> Result<Vec<Face>, Refusal> {
    let mut out = Vec::new();
    for e in crate::walk::all(&b.effects) {
        let k = match e {
            Effect::CreateEmblem(a) => {
                out.push(emblem(std::slice::from_ref(&**a), st)?);
                continue;
            }
            Effect::CreateEmblemOf(abs) | Effect::EmblemFor(_, abs) => {
                out.push(emblem(abs, st)?);
                continue;
            }
            // CR 701.54c: the Ring's emblem, one face for the whole program.
            Effect::KeywordAct(a) if matches!(**a, KeywordAct::RingTempts(_)) => {
                out.push(ring_emblem(st)?);
                continue;
            }
            Effect::CreateTokens(k)
            | Effect::CreateTokenAndAttach(k)
            | Effect::CreateTokensSized(k, ..) => k,
            _ => continue,
        };
        if k.count != Value::Fixed(0) {
            out.push(face(&k.face, st)?);
        }
    }
    Ok(out)
}

/// The card id of the card of the program named `name`: a card's name id is its own id
/// (`gx-bench` `name_cards`); `None` for a name no card of it has.
pub fn named_card(name: &str, st: &Subtypes) -> Option<u16> {
    st.card_name(name)
        .filter(|&id| id < crate::filter::EXTRA_NAME_BASE)
}

/// The body an ability resolves, if it has one.
fn body_of(a: &Ability) -> Option<&Body> {
    match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => Some(b),
        _ => None,
    }
}

/// The names of the cards a card's effects make tokens of (CR 111.11): each
/// must stand in the program beside its maker.
pub fn named_cards(c: &Card) -> impl Iterator<Item = &str> {
    c.abilities
        .iter()
        .filter_map(move |a| match a {
            Ability::Anchored { ability, .. } => body_of(ability),
            a => body_of(a),
        })
        .flat_map(|b| crate::walk::all(&b.effects))
        .filter_map(|e| match e {
            Effect::CreateTokens(k)
            | Effect::CreateTokenAndAttach(k)
            | Effect::CreateTokensSized(k, ..) => k.face.card_named(),
            _ => None,
        })
}

/// The token face of a replacement's rider (its count is one), pushed as the
/// next rider index of the face.
fn repl_face(
    token: &gx_ir::tokens::CreateTokens,
    r: &mut Rows,
    st: &Subtypes,
) -> Result<(), Refusal> {
    if let Value::Fixed(1) = token.count {
        r.repl.push(face(&token.face, st)?);
        Ok(())
    } else {
        Err("engine:replacement token count".into())
    }
}

/// The token faces of a card's routines, in the order
/// [`crate::layout::compile`] numbers them.
pub fn rows(c: &Card, st: &Subtypes) -> Result<Rows, Refusal> {
    let mut r = Rows::default();
    for a in &c.abilities {
        match a {
            Ability::Spell(b) => r.spell = body(b, st)?,
            Ability::Activated { body: b, .. } => r.abilities.push(body(b, st)?),
            Ability::Triggered { body: b, .. } => r.triggers.push(body(b, st)?),
            Ability::Keyword(_)
            | Ability::Static(_)
            | Ability::Enter(_)
            | Ability::CostMod(_)
            | Ability::Scoped(_)
            | Ability::Casting(_)
            | Ability::Prototype { .. }
            | Ability::CantBeCountered(_)
            | Ability::CantBeCopied
            // SEAM-LAY-1 (seam 12-04): refused by `crate::layout::pending`.
            | Ability::ColourIndicator(_)
            | Ability::CounterBand(_)
            | Ability::EntersPrepared
            | Ability::CanBeCommander
            | Ability::DeckCopies(_)
            | Ability::TriggersAgain(_)
            // CR 607.2m: an anchored ability contributes the body of the
            // trigger it wraps, in the row `layout::compile` numbers it by; an
            // anchored ability of another kind carries no table and is
            // refused by `crate::anchor` where the face is compiled.
            => {}
            Ability::Anchored { ability, .. } => {
                if let Ability::Triggered { body: b, .. } = &**ability {
                    r.triggers.push(body(b, st)?);
                }
            }
            Ability::Replacement(x) => repl_rows(x, &mut r, st)?,
        }
    }
    Ok(r)
}

/// The token faces of a replacement, a conditional one's with those of the one it wraps.
fn repl_rows(x: &Repl, r: &mut Rows, st: &Subtypes) -> Result<(), Refusal> {
    match x {
        Repl::OnYourTurn(x) | Repl::When { repl: x, .. } => repl_rows(x, r, st),
        Repl::DiesExileInstead { token, .. }
        | Repl::DiesExileInsteadReflexive { token, .. }
        | Repl::TokensChange { token, .. }
        | Repl::PreventDamageFrom {
            then: gx_ir::shield::FromThen::Tokens(token),
            ..
        } => repl_face(token, r, st),
        Repl::DamageBody(b) => b.steps.iter().try_for_each(|s| match &s.act {
            BodyAct::Tokens(token) => repl_face(token, r, st),
            _ => Ok(()),
        }),
        Repl::DrawInstead {
            instead:
                DrawnInstead::Step(BodyStep {
                    act: BodyAct::Tokens(token),
                    ..
                }),
            ..
        } => repl_face(token, r, st),
        // Each alternative of an optional replacement is a rider face, in the order the
        // entries are made.
        Repl::TokensMay(faces) | Repl::TokensEach { tokens: faces, .. } => {
            faces.iter().try_for_each(|token| repl_face(token, r, st))
        }
        // The change a kind-limited replacement wraps takes its token's place in the same order.
        Repl::TokensOf { change, .. } => repl_rows(change, r, st),
        Repl::GainLifePlus(_)
        | Repl::GainLifeTimes(_)
        | Repl::Deed { .. }
        | Repl::PutCounters(_)
        | Repl::GainLifeInstead { .. }
        | Repl::LoseLifeTimes { .. }
        | Repl::DrawInstead { .. }
        | Repl::TextInstead(..)
        | Repl::TokensTimes(_)
        | Repl::FirstTokensCopyHost
        | Repl::AnyTokensTimes(_)
        | Repl::DamageMultiply { .. }
        | Repl::DamagePlus { .. }
        | Repl::PreventDamage { .. }
        | Repl::PreventDamageAmount { .. }
        | Repl::RedirectDamage { .. }
        | Repl::PreventDamageCounters { .. }
        | Repl::PreventDamageThen { .. }
        | Repl::PreventDamageFrom {
            then: gx_ir::shield::FromThen::EachOpponentMills(_),
            ..
        }
        | Repl::DamageEdit(_)
        | Repl::Entering(_)
        | Repl::ToGraveyardInstead { .. }
        | Repl::Revealed(_)
        | Repl::DiesInstead { .. }
        | Repl::LeavesExiled
        | Repl::AsResolves(..)
        | Repl::MovedThen { .. }
        | Repl::SelfToLibraryShuffled { .. }
        | Repl::SelfDiscardedInstead { .. }
        | Repl::MayDiscardOnTop { .. }
        | Repl::RegenerateSelf
        | Repl::CantEnter { .. }
        | Repl::CantCast { .. }
        | Repl::SkipStep { .. }
        | Repl::SkipCombat { .. }
        | Repl::TokensUnderYou
        | Repl::UmbraArmor
        | Repl::RollExtraDieLowest => Ok(()),
    }
}
