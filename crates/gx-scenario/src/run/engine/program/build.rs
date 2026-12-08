//! `gx-scenario::run::engine::program::build`: one def compiled to its row.

use super::*;

impl ScenarioProgram {
    pub(super) fn row(
        d: &Def,
        i: usize,
        ids: &mut Ids,
        mana_subs: &[(String, bool)],
        mutation: Mutation,
    ) -> Result<Row, String> {
        let (power, toughness) = d.pt.unwrap_or((0, 0));
        let (mut cost, flex) = pips::spell_cost(d.cost.as_deref().unwrap_or(""))?;
        let mut face = Face {
            types: d.types,
            supertypes: d.supertypes,
            power,
            toughness,
            name: u32::try_from(i + 1).unwrap_or(u32::MAX),
            no_cost: d.cost.is_none(),
            ..Face::default()
        };
        let cost_colours = face::pips_colours(&cost);
        face::build(&mut face, &d.face, &cost);
        if matches!(
            mutation,
            Mutation::ManaCostFree | Mutation::SpellCostDropped
        ) {
            cost = [0; 8];
        }
        face.mana_value = cost.iter().sum::<u8>() + pips::flex_value(&flex);
        let choices = d.mana.choice.count_ones() as usize;
        if d.activated.len() + d.attach.ability_count() + choices > ABILITIES {
            return Err(format!("at most {ABILITIES} activated abilities"));
        }
        let mut abilities = ability::activated(&d.activated, ids, mutation)?;
        attach::abilities(&d.attach, mutation, &mut abilities)?;
        mana::abilities(
            &d.mana,
            mutation,
            mana::def_subtype(d, mana_subs),
            &mut abilities,
        )?;
        mana::basic_abilities(d, mutation, &mut abilities)?;
        if abilities.len() > ABILITIES {
            return Err(format!("at most {ABILITIES} activated abilities"));
        }
        let targets: Vec<Target> = (0..d.targets.len())
            .map(|i| words::filtered(d, i, ids, mutation))
            .collect::<Result<_, _>>()?;
        attach::face(&mut face, &d.attach, &targets);
        let mut timing = if d.types & INSTANT != 0 {
            Timing::Instant
        } else {
            Timing::Sorcery
        };
        let ctx = mutant::FaceCtx {
            name: &d.name,
            has_pt: d.pt.is_some(),
            is_vehicle: d.statics.subtypes.iter().any(|s| s == "Vehicle"),
            cost_colours,
            unmasked_colours: d.face.colours | cost_colours,
        };
        face::mutate(mutation, &ctx, &mut face, &mut timing);
        Ok(Row {
            statics: attach::statics(&d.attach, i)?,
            triggers: ability::triggered(&d.triggered, ids, mutation)?,
            granted: ability::granted(&d.granted_triggers, d.triggered.len(), ids, mutation)?,
            face,
            timing,
            cost,
            flex,
            targets: if mutation == Mutation::SpellTargetsDropped
                || (mutation == Mutation::AuraUntargeted && d.attach.kind == 1)
            {
                Vec::new()
            } else {
                targets
            },
            ops: row_ops(d, mutation)?,
            consts: words::pool(Vec::new(), &d.filters, ids, mutation)?,
            spell: d.types & (INSTANT | 1 << 13) != 0 || d.attach.kind == 1 || d.cost.is_some(),
            x: d.x,
            modes: d.modes,
            divide: d.divide,
            up_to: d.up_to,
            abilities,
            regs: regs_of(d.does.as_deref()),
            layout: faces::layout(&d.faces, mutation),
            split: faces::split_flags(&d.faces, faces::layout(&d.faces, mutation)),
            ward: pips(d.face.ward.as_deref().unwrap_or(""), false)?,
            ward_life: d.face.ward_life,
            hexproof_from: (d.face.hexproof_from_colours, d.face.hexproof_from_types),
            repl_defs: repl::defs(d, mutation),
            ..Row::default()
        })
    }
}
