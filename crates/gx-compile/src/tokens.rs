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
//! Refusals: `engine:token back face` (a back with a back), `engine:token makes tokens` (a token whose ability makes
//! tokens: one level of faces) and `engine:token ability` (a token ability
//! the card path refuses).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::keyword::Keyword;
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

fn makes_tokens(b: &Body) -> bool {
    crate::walk::all(&b.effects).iter().any(|e| {
        matches!(
            e,
            Effect::CreateTokens(_)
                | Effect::CreateTokensTapped(_)
                | Effect::CreateTokensSized(..)
                | Effect::CreateTokenAndAttach(_)
                | Effect::CreateTokensAttached(..)
                | Effect::CreateTokensAttacking(..)
                | Effect::CreateTokensAttackingOrWalker(..)
                | Effect::CreateTokensBlocking(..)
                | Effect::CreateEmblem(_)
                | Effect::CreateEmblemOf(_)
        ) || matches!(e, Effect::KeywordAct(a) if matches!(**a, KeywordAct::RingTempts(_)))
    })
}

/// One face as a card row.
pub fn face(f: &TokenFace, st: &Subtypes) -> Result<Face, Refusal> {
    made(f, false, st)
}

/// One face as a card row, entering tapped when `tapped` (CR 614.1d).
fn made(f: &TokenFace, tapped: bool, st: &Subtypes) -> Result<Face, Refusal> {
    let nested = f.abilities.iter().any(|a| match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => makes_tokens(b),
        _ => false,
    });
    if nested {
        return Err("engine:token makes tokens".into());
    }
    // One back face: a back's own back refuses.
    let back = match &f.back {
        None => None,
        Some(b) if b.back.is_some() => return Err("engine:token back face".into()),
        Some(b) => Some(Box::new(made(b, false, st)?)),
    };
    let card = Card {
        types: f.types.clone(),
        supertypes: f.supertypes.clone(),
        subtypes: f.subtypes.clone(),
        cost: None,
        pt: f.pt,
        abilities: f.abilities.clone(),
        paragraphs: Vec::new(),
    };
    let mut row = layout::compile(&card, st).map_err(|_| "engine:token ability".to_owned())?;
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
        row.enter.tapped |= tapped;
    } else {
        row.enter.made_tapped = tapped;
    }
    Ok(Face {
        key: f.clone(),
        tapped,
        name: f.name(),
        row: Box::new(row),
        back,
        emblem: false,
    })
}

/// An emblem's face (CR 114.1, 114.3): a row of its one ability, with no
/// types, no cost, no size and no name. Only a static, triggered or
/// activated ability is one (CR 113.6, 114.4); an emblem whose ability makes
/// tokens or emblems refuses as a token's does (no nested link).
fn emblem(abilities: &[Ability], st: &Subtypes) -> Result<Face, Refusal> {
    for a in abilities {
        let nested = match a {
            Ability::Activated { body: b, .. } | Ability::Triggered { body: b, .. } => {
                makes_tokens(b)
            }
            Ability::Static(_) => false,
            _ => return Err("engine:emblem ability".into()),
        };
        if nested {
            return Err("engine:token makes tokens".into());
        }
    }
    let card = Card {
        types: Vec::new(),
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: None,
        abilities: abilities.to_vec(),
        paragraphs: Vec::new(),
    };
    let mut row = layout::compile(&card, st).map_err(|_| "engine:emblem ability".to_owned())?;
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
        let (k, tapped) = match e {
            Effect::CreateEmblem(a) => {
                out.push(emblem(std::slice::from_ref(&**a), st)?);
                continue;
            }
            Effect::CreateEmblemOf(abs) => {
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
            | Effect::CreateTokensBlocking(k, _) => (k, false),
            Effect::CreateTokensTapped(k) => (k, true),
            Effect::CreateTokensSized(k, ..) => (k, false),
            Effect::CreateTokensAttached(k, _, tapped)
            | Effect::CreateTokensAttacking(k, tapped, _)
            | Effect::CreateTokensAttackingOrWalker(k, tapped, _) => (k, *tapped),
            _ => continue,
        };
        if k.count != Value::Fixed(0) {
            out.push(made(&k.face, tapped, st)?);
        }
    }
    Ok(out)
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
            | Ability::CantBeCountered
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
            | Ability::Replacement(
                Repl::PreventCombatDamageToSelf
                | Repl::GainLifePlus(_)
                | Repl::GainLifeTimes(_)
                | Repl::GetEnergyTimes(_)
                | Repl::PutCounters(_)
                | Repl::GainLifeInstead { .. }
                | Repl::DrawInstead { .. }
                | Repl::TokensTimes(_)
                | Repl::DamageMultiply { .. }
                | Repl::DamagePlus { .. }
                | Repl::PreventDamage { .. }
                | Repl::PreventDamageAmount { .. }
                | Repl::RedirectDamage { .. }
                | Repl::PreventDamageCounters { .. }
                | Repl::PreventDamageThen { .. }
                | Repl::OnYourTurn(_)
                | Repl::When { .. }
                | Repl::PreventDamageFrom {
                    then: gx_ir::shield::FromThen::EachOpponentMills(_),
                    ..
                }
                | Repl::DamageEdit(_)
                | Repl::EntersTapped(_)
                | Repl::EntersUntapped(_)
                | Repl::ToGraveyardInstead { .. }
                | Repl::DiesInstead { .. }
                | Repl::SelfToLibraryShuffled { .. }
                | Repl::SelfDiscardedInstead { .. }
                | Repl::RegenerateSelf
                | Repl::CantEnter { .. }
                | Repl::CantCast { .. }
                | Repl::SkipStep { .. }
                | Repl::UmbraArmor,
            ) => {}
            Ability::Anchored { ability, .. } => {
                if let Ability::Triggered { body: b, .. } = &**ability {
                    r.triggers.push(body(b, st)?);
                }
            }
            Ability::Replacement(
                Repl::DiesExileInstead { token, .. }
                | Repl::DiesExileInsteadReflexive { token, .. }
                | Repl::TokensChange { token, .. }
                | Repl::PreventDamageFrom {
                    then: gx_ir::shield::FromThen::Tokens(token),
                    ..
                },
            ) => repl_face(token, &mut r, st)?,
            // The change a kind-limited replacement wraps takes its token's
            // place in the same order.
            // Each alternative of an optional replacement is a rider face, in
            // the order the entries are made.
            Ability::Replacement(Repl::TokensMay(faces) | Repl::TokensEach { tokens: faces, .. }) => {
                faces.iter().try_for_each(|token| repl_face(token, &mut r, st))?;
            }
            Ability::Replacement(Repl::TokensOf { change, .. }) => {
                if let Repl::TokensChange { token, .. } = &**change {
                    repl_face(token, &mut r, st)?;
                }
            }
        }
    }
    Ok(r)
}
