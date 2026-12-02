//! `gx-scenario::run::engine::program::cr2_tokens`: the `tokens` lane's card-table
//! words compiled for the engine (CR 111.10, 114). `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_tokens::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_tokens::M;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, seat};

impl ScenarioProgram {
    /// The card id of the token face def `name` is (CR 111.3), as the
    /// `token` word binds it.
    pub fn token_face(&self, name: &str) -> Option<u16> {
        let row = u16::try_from(self.def_of(name)?).ok()?;
        gx_view::repl_index::stub::FIRST.checked_sub(1 + row)
    }
}

/// The `tokens` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[
    // "Whenever a permanent is turned face up" (CR 701.40g, 701.58g, 708.8).
    TriggerWord {
        name: "turned-face-up",
        on: |_| (On::TurnedFaceUp, seat::ANY),
    },
    // "Whenever you manifest dread" (CR 701.62b).
    TriggerWord {
        name: "manifests-dread",
        on: |m| {
            let on = if m == Mutation::Cr2Tokens(M::DreadTriggerSilent) {
                On::Tapped
            } else {
                On::ManifestDread
            };
            (on, seat::YOU)
        },
    },
];

/// The `tokens` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    let w = &d.cr2_tokens;
    // CR 114.3: an emblem has no card types, so it is no card or permanent.
    if w.emblem_face {
        row.face.types = 0;
        match mutation {
            Mutation::Cr2Tokens(M::EmblemIsCard) => row.face.types = super::CREATURE,
            Mutation::Cr2Tokens(M::EmblemHasColour) => row.face.colours = 1,
            _ => {}
        }
    }
    // CR 701.36a: populate copies the creature it targets.
    if w.populate && mutation == Mutation::Cr2Tokens(M::PopulateNone) {
        row.ops = super::routine(Some("RET"))?;
    }
    // CR 701.58e: cloaking multiple cards cloaks them one at a time; drop the second
    // or wrap both in one simultaneous batch.
    if mutation == Mutation::Cr2Tokens(M::CloakOnlyOnce)
        && let Some(t) = d.does.as_deref()
        && t.contains("MANIFEST r1, ctx.controller, #1")
    {
        row.ops = super::routine(Some(&t.replace("MANIFEST r1, ctx.controller, #1;", "")))?;
    }
    if mutation == Mutation::Cr2Tokens(M::CloakSimultaneous)
        && let Some(t) = d.does.as_deref()
        && t.contains("MANIFEST r0, ctx.controller, #1; MANIFEST r1, ctx.controller, #1;")
    {
        row.ops = super::routine(Some(&t.replace(
            "MANIFEST r0, ctx.controller, #1; MANIFEST r1, ctx.controller, #1;",
            "BATCH_OPEN; MANIFEST r0, ctx.controller, #1; MANIFEST r1, ctx.controller, #1; BATCH_CLOSE;",
        )))?;
    }
    if w.kind.as_deref() == Some("Shard")
        && mutation == Mutation::Cr2Tokens(M::ShardDrawsFirst)
        && let Some(a) = row.abilities.first_mut()
    {
        // CR 111.10e broken: draw a card, then scry 1.
        a.ops = super::routine(Some(
            "DRAW ctx.controller, #1; SCRY ctx.controller, #1, ctx.controller; SET_OP s0, s0, #0; RET",
        ))?;
    }
    if matches!(w.kind.as_deref(), Some("Powerstone" | "Vibranium"))
        && mutation == Mutation::Cr2Tokens(M::RestrictionIgnored)
    {
        // CR 111.10h, 106.6 broken: the token's mana carries class 0 (unrestricted).
        use gx_state::event::mana;
        for a in &mut row.abilities {
            for c in &mut a.consts {
                let k = mana::key_of(*c);
                *c = mana::word(
                    mana::key(0, mana::ty(k), mana::attr(k)),
                    mana::count(*c) as u8,
                );
            }
        }
    }
    if w.kind.is_some() {
        match mutation {
            // CR 111.10: the predefined token has the abilities it lists.
            Mutation::Cr2Tokens(M::KindEffectsLost) => {
                for a in &mut row.abilities {
                    a.ops = vec![Op::ZERO; 1];
                }
            }
            // CR 111.10a to 111.10x: its types and subtypes.
            Mutation::Cr2Tokens(M::KindTypesLost) => row.face.types = 0,
            _ => {}
        }
    }
    // CR 701.40g broken: an instant or sorcery card with no spell routine
    // reads as a creature in the card table so TURN_FACE_UP turns it face up.
    if mutation == Mutation::Cr2Tokens(M::SpellTurnsFaceUp)
        && d.does.is_none()
        && row.face.types & (super::INSTANT | super::SORCERY) != 0
    {
        row.face.types = super::CREATURE;
    }
    Ok(())
}

/// The `tokens` lane's links between rows, after every row is built: each
/// `emblem "NAME"` spell creates an emblem of def NAME (CR 114.1, 114.2).
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for d in defs {
        // CR 111.9: a legendary token is a legendary permanent of its name.
        if let (Some(t), Mutation::Cr2Tokens(M::LegendaryTokenNameLost)) = (&d.token, mutation)
            && let Some(r) = p.def_of(&t.name).and_then(|r| p.rows.get_mut(r))
        {
            r.face.supertypes &= !super::LEGENDARY;
        }
    }
    // CR 114.4: the emblem's abilities do nothing in the command zone.
    if mutation == Mutation::Cr2Tokens(M::EmblemInert) {
        for (i, d) in defs.iter().enumerate() {
            if let (true, Some(r)) = (d.cr2_tokens.emblem_face, p.rows.get_mut(i)) {
                r.triggers.clear();
                r.statics.clear();
            }
        }
    }
    // CR 111.10j, 111.10k: a predefined Role token's static abilities are dropped.
    if matches!(
        mutation,
        Mutation::Cr2Tokens(M::RoleStaticDropped) | Mutation::Cr2Tokens(M::KindEffectsLost)
    ) {
        for (i, d) in defs.iter().enumerate() {
            if let (Some(_), Some(r)) = (&d.cr2_tokens.kind, p.rows.get_mut(i)) {
                r.statics.clear();
            }
        }
    }
    for (i, d) in defs.iter().enumerate() {
        let Some(name) = &d.cr2_tokens.emblem else {
            continue;
        };
        let face = p
            .def_of(name)
            .ok_or((i, format!("emblem {name:?} has no def")))?;
        let card = p
            .token_face(name)
            .ok_or((i, "too many defs for emblem faces".to_owned()))?;
        p.bind(card, face).map_err(|e| (i, e))?;
        // CR 114.1: the emblem is created in the command zone, under its
        // creator (CR 114.2); the mutation makes it a token on the field.
        let text = match mutation {
            Mutation::Cr2Tokens(M::EmblemNoneMade) => "RET".to_owned(),
            _ => format!("CREATE_EMBLEM #{card}, ctx.controller\nRET"),
        };
        let ops = super::routine(Some(&text)).map_err(|e| (i, e))?;
        if let Some(r) = p.rows.get_mut(i) {
            r.ops = ops;
            r.regs = r.regs.max(2);
            r.spell = true;
        }
    }
    Ok(())
}
