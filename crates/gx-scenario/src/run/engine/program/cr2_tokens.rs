//! `gx-scenario::run::engine::program::cr2_tokens`: the `tokens` lane's card-table
//! words compiled for the engine (CR 111.10, 114). `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_tokens::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_tokens::M;
use crate::run::engine::mutant::pb13b::M as MPb;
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
    // "Whenever a permanent is turned face up" (CR 701.40g, 701.58g, 708.8):
    // a convert is a `SetFace`, not a turn face up or down (CR 701.28b).
    TriggerWord {
        name: "turned-face-up",
        on: |m| {
            let on = if m == Mutation::FaceUpHearsConvert {
                On::Transforms
            } else {
                On::TurnedFaceUp
            };
            (on, seat::ANY)
        },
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

/// Applies `token-kind` row mutations for a single predefined token def.
fn mutate_kind(kind: &str, d: &Def, mutation: Mutation, row: &mut Row) -> Result<(), String> {
    let first = row.abilities.first_mut().map(|a| &mut a.cost);
    crate::run::engine::mutant::cr_1xx_a::token_kind_cost(kind, mutation, first);
    // CR 111.10w broken: a Vibranium token loses indestructible.
    if mutation == Mutation::Pb13b(MPb::PredefinedTokenWrong) && kind == "Vibranium" {
        row.face.keywords &= !gx_view::chars::kw::INDESTRUCTIBLE;
    }
    let Mutation::Cr2Tokens(m) = mutation else {
        return Ok(());
    };
    match (kind, m) {
        ("Shard", M::ShardDrawsFirst) => {
            if let Some(a) = row.abilities.first_mut() {
                // CR 111.10e broken: draw a card, then scry 1.
                a.ops = super::routine(Some(
                    "DRAW ctx.controller, #1; SCRY ctx.controller, #1, ctx.controller; SET_OP s0, s0, #0; RET",
                ))?;
            }
        }
        ("Mutagen", M::MutagenCounterLost) => {
            if let Some(a) = row.abilities.first_mut() {
                // CR 111.10v broken: the ability does not add the +1/+1 counter.
                a.ops = super::routine(Some("RET"))?;
            }
        }
        ("Lander", M::LanderEntersUntapped) => {
            if let Some(a) = row.abilities.first_mut() {
                // CR 111.10u broken: PUT_ONTO_BATTLEFIELD flag 0 (untapped) instead of 1 (tapped).
                a.ops = super::routine(Some(
                    "LOAD r0, #1; SEARCH r0, #0, ctx.controller; FOR_EACH_IN r1, s0, #5; PUT_ONTO_BATTLEFIELD r1, ctx.controller, #0; NEXT #2; SHUFFLE ctx.controller; RET",
                ))?;
            }
        }
        ("Lander", M::LanderAtSorcerySpeed) => {
            if let Some(a) = row.abilities.first_mut() {
                // CR 111.10u broken: the ability is activated only as a sorcery.
                a.timing = gx_prog::spell::Timing::Sorcery;
            }
        }
        ("Incubator", M::IncubatorTransformLost) => {
            if let Some(a) = row.abilities.first_mut() {
                // CR 111.10i, 701.53b broken: the transform ability does nothing.
                a.ops = super::routine(Some("RET"))?;
            }
        }
        ("Incubator", M::IncubatorAtSorcerySpeed) => {
            if let Some(a) = row.abilities.first_mut() {
                // CR 111.10i, 701.53b broken: the ability is activated only as a sorcery.
                a.timing = gx_prog::spell::Timing::Sorcery;
            }
        }
        ("Map", M::ExploreCounterOnLand) => {
            if let (Some(a), Some(def_a)) = (row.abilities.first_mut(), d.activated.first()) {
                // CR 111.10s broken: a land on top wrongly puts a +1/+1 counter
                // on the exploring creature as well as putting the land in hand.
                let bad = def_a
                    .does
                    .replace("FOR_EACH_IN r1, s0, #12;", "FOR_EACH_IN r1, s0, #13;")
                    .replace("JUMP_IF_NOT r2, #7;", "JUMP_IF_NOT r2, #8;")
                    .replace("JUMP_IF_NOT r3, #11;", "JUMP_IF_NOT r3, #12;")
                    .replace(
                        "MOVE r1, #1, #0; RET;",
                        "MOVE r1, #1, #0; ADD_COUNTERS r0, #1, #1; RET;",
                    );
                a.ops = super::routine(Some(&bad))?;
            }
        }
        ("Powerstone" | "Vibranium", M::RestrictionIgnored) => {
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
        // CR 111.10: the predefined token has the abilities it lists.
        (_, M::KindEffectsLost) => {
            for a in &mut row.abilities {
                a.ops = vec![Op::ZERO; 1];
            }
        }
        // CR 111.10a to 111.10x: its types and subtypes.
        (_, M::KindTypesLost) => row.face.types = 0,
        _ => {}
    }
    Ok(())
}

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
    // CR 701.36b broken: no token to choose, yet a blank token is made.
    if w.populate && mutation == Mutation::Cr2Tokens(M::PopulateWithoutToken) {
        row.targets.clear();
        row.ops = super::routine(Some("CREATE_TOKEN r1, #0, ctx.controller; RET"))?;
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
    if let Some(kind) = w.kind.as_deref() {
        mutate_kind(kind, d, mutation, row)?;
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

/// Installs Young Hero's intervening-if condition (`toughness <= 3` on the
/// enchanted creature, CR 111.10r, 603.4) into `p.conds`, keyed by the granted
/// trigger's routine: its source is the creature, not the Role.
fn link_role_conds(p: &mut ScenarioProgram, defs: &[&Def]) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        if d.cr2_tokens.kind.as_deref() != Some("RoleYoungHero") {
            continue;
        }
        for k in 0..d.granted_triggers.len() {
            let at = d.triggered.len() + k;
            let r = (at < super::ABILITIES)
                .then(|| u16::try_from(i * super::ABILITIES + at).ok())
                .flatten()
                .and_then(|r| super::TRIGGER_ROUTINES.checked_add(r))
                .ok_or((i, "too many triggered abilities".to_owned()))?;
            let mut f = gx_prog::filter::Filter::ANY;
            f.n = 1;
            f.atoms[0] = gx_prog::filter::Atom {
                kind: gx_prog::filter::atom::TOUGHNESS,
                cmp: gx_prog::filter::cmp::LE,
                value: 3,
                clauses: 1,
            };
            f.atoms_n = 1;
            p.conds.insert(
                r,
                gx_prog::spell::Cond {
                    kind: gx_prog::spell::cond::SOURCE,
                    filter: f.with_reads(),
                    cmp: 0,
                    value: 0,
                },
            );
        }
    }
    Ok(())
}

/// Applies the `cr2_tokens` Role mutations to every `token-kind` row.
fn mutate_roles(p: &mut ScenarioProgram, defs: &[&Def], mutation: Mutation) {
    let Mutation::Cr2Tokens(m) = mutation else {
        return;
    };
    for (i, d) in defs.iter().enumerate() {
        let Some(kind) = d.cr2_tokens.kind.as_deref() else {
            continue;
        };
        let Some(r) = p.rows.get_mut(i) else {
            continue;
        };
        match m {
            M::KindEffectsLost => {
                r.statics.clear();
                r.triggers.clear();
                r.granted.clear();
            }
            M::RoleStaticDropped => r.statics.clear(),
            M::RoleBonusLost
                if matches!(
                    kind,
                    "RoleWicked" | "RoleVirtuous" | "RoleRoyal" | "RoleSorcerer"
                ) =>
            {
                r.statics.retain(|st| {
                    !matches!(
                        p.parts.get(&st.routine).map(|pt| pt.op),
                        Some(gx_view::ce::part::Op::ModPt | gx_view::ce::part::Op::ModPtCount)
                    )
                });
            }
            M::WickedNoDrain if kind == "RoleWicked" => r.triggers.clear(),
            M::VirtuousCountsNone if kind == "RoleVirtuous" => r.statics.clear(),
            M::RoyalNoWard if kind == "RoleRoyal" => {
                r.statics.retain(|st| {
                    p.parts.get(&st.routine).map(|pt| pt.op)
                        != Some(gx_view::ce::part::Op::AddKeywords)
                });
            }
            M::SorcererNoScry if kind == "RoleSorcerer" => r.granted.clear(),
            M::YoungHeroNoCounter if kind == "RoleYoungHero" => r.granted.clear(),
            _ => {}
        }
    }
}

/// Compiles every def's `incubate N "NAME"` word and binds its token face id
/// (CR 701.53a).
fn link_incubate(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    use gx_view::sba_cand::counter::PLUS_ONE;
    for (i, d) in defs.iter().enumerate() {
        let Some(inc) = &d.cr2_tokens.incubate else {
            continue;
        };
        let face = p
            .def_of(&inc.name)
            .ok_or_else(|| (i, format!("incubate {:?} has no def", inc.name)))?;
        let card = p
            .token_face(&inc.name)
            .ok_or_else(|| (i, "too many defs for incubate token faces".to_owned()))?;
        p.bind(card, face).map_err(|e| (i, e))?;
        let text = if mutation == Mutation::Cr2Tokens(M::IncubateNoCounters) {
            format!("CREATE_TOKEN r2, #{card}, ctx.controller\nRET")
        } else {
            format!(
                "CREATE_TOKEN r2, #{card}, ctx.controller\nADD_COUNTERS r2, #{PLUS_ONE}, #{}\nRET",
                inc.n
            )
        };
        let ops = super::routine(Some(&text)).map_err(|e| (i, e))?;
        if let Some(r) = p.rows.get_mut(i) {
            r.ops = ops;
            r.regs = r.regs.max(3);
            r.spell = true;
        }
    }
    Ok(())
}

/// Compiles every def's `token-copy-except` word into a program template and a
/// `CREATE_TOKEN_COPY_EXCEPT` routine (CR 707.9b).
fn link_copy_except(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
) -> Result<(), (usize, String)> {
    use gx_prog::copy::{self, CopyExcept, flag};
    for (i, d) in defs.iter().enumerate() {
        let Some(ex) = &d.cr2_tokens.copy_except else {
            continue;
        };
        let mut tmpl = CopyExcept::NONE;
        if let Some(c) = ex.colours {
            tmpl.flags |= flag::SET_COLOURS;
            tmpl.colours = c;
        }
        if let Some((pow, tou)) = ex.pt {
            tmpl.flags |= flag::SET_PT;
            (tmpl.power, tmpl.toughness) = (pow, tou);
        }
        if ex.no_cost {
            tmpl.flags |= flag::NO_COST;
        }
        if ex.if_creature {
            tmpl.flags |= flag::IF_CREATURE;
        }
        tmpl.add_types = ex.add_types;
        tmpl.remove_supertypes = u8::from(ex.not_legendary) << 1;
        tmpl.add_keywords = ex.keywords;
        for (slot, name) in tmpl.add_subtypes.iter_mut().zip(&ex.add_subtypes) {
            *slot = ids.id(name);
        }
        if let Some(n) = &ex.name {
            let at = p
                .names
                .get(n)
                .ok_or_else(|| (i, format!("copy name {n:?} is no def")))?;
            tmpl.name = u32::try_from(at + 1).map_err(|_| (i, "name id".to_owned()))?;
        }
        let id = match p.copy_excepts.iter().position(|e| *e == tmpl) {
            Some(idx) => u16::try_from(idx + 1).map_err(|_| (i, "too many copy_excepts".into()))?,
            None => {
                let id = u16::try_from(p.copy_excepts.len() + 1)
                    .ok()
                    .filter(|&n| n <= copy::MAX_TEMPLATES)
                    .ok_or_else(|| (i, "too many copy_except templates".to_owned()))?;
                p.copy_excepts.push(tmpl);
                id
            }
        };
        let packed = copy::pack_op(1, false, id);
        let text = format!("CREATE_TOKEN_COPY_EXCEPT #{packed}, r0, ctx.controller\nRET");
        let ops = super::routine(Some(&text)).map_err(|e| (i, e))?;
        if let Some(r) = p.rows.get_mut(i) {
            r.ops = ops;
            r.regs = r.regs.max(2);
            r.spell = true;
        }
    }
    Ok(())
}

/// The `tokens` lane's links between rows, after every row is built: each
/// `emblem "NAME"` spell creates an emblem of def NAME (CR 114.1, 114.2),
/// each `incubate N "NAME"` spell creates an Incubator token with N +1/+1
/// counters (CR 701.53a), and each `token-copy-except` spell compiles its
/// copy-exception template (CR 707.9b).
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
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
    link_role_conds(p, defs)?;
    mutate_roles(p, defs, mutation);
    link_incubate(p, defs, mutation)?;
    link_copy_except(p, defs, ids)?;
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
