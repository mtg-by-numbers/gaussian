//! Table test for every [`Rule`] variant across effects (one object, locked/live set)
//! and permanent statics (`rule::part`, `statics::row`, alone, tax), plus `block-extra-effect-dropped`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::rule::{self as rmod, *};
use gx_compile::statics::{Op, Scope};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::rule::{Attacked, Declared, Happening, Rule};
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_ir::{ability::Ability, card::Card, change::Change};

fn eff(r: &Rule, on: Recipient) -> String {
    let c = Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![Change::Rule(Box::new(r.clone()))],
        on,
    };
    let mut b = Body::default();
    b.effects.push(Effect::Continuous(c));
    let mut card = Card::default();
    card.abilities.push(Ability::Spell(b));
    match gx_compile::effects::rows(&card, &Subtypes::default()) {
        Ok(rows) => match &rows.spell[0][0].block {
            Some(c) => format!("{:?}/{}", c.kind, c.pips[0]),
            None => format!("{:?}", rows.spell[0][0].op),
        },
        Err(m) => m,
    }
}

fn st(r: &Rule, scope: IrScope, cond: Option<StaticCond>) -> String {
    let s = StaticAbility {
        scope,
        changes: vec![Change::Rule(Box::new(r.clone()))],
        cond,
    };
    let mut cb = Vec::new();
    match gx_compile::statics::row(&s, &Subtypes::default(), &mut cb) {
        Ok(row) => match (row.parts.as_slice(), cb.as_slice()) {
            ([p], [c]) if p.op == Op::Rule(MUST_ATTACK) => format!("goad:{:?}", c.kind),
            ([p], []) => format!("{:?}", p.op),
            ([], [c]) => format!("{:?}/{}", c.kind, c.pips[0]),
            other => panic!("{other:?}"),
        },
        Err(m) => m,
    }
}

type Row = (Rule, String, String, Option<String>, String);
fn plain(r: Rule, b: u16) -> Row {
    let o = format!("Rule({b})");
    (r, o.clone(), o.clone(), Some(o.clone()), o)
}
fn rr(r: Rule, w: &str, s: &str) -> Row {
    let ef = format!("engine:{w} effect");
    (
        r,
        ef.clone(),
        ef,
        Some(format!("engine:{w} part")),
        s.into(),
    )
}
fn eo(r: Rule, b: u16, p: &str, s: &str) -> Row {
    let o = format!("Rule({b})");
    (r, o.clone(), o, Some(format!("engine:{p} part")), s.into())
}
fn br(r: Rule, m: &str, s: &str) -> Row {
    let e = format!("engine:{m}");
    (r, e.clone(), e, None, s.into())
}
fn bs(r: Rule, k: &str, m: &str) -> Row {
    (r, k.into(), format!("engine:{m} set"), None, k.into())
}

#[test]
fn every_rule_variant_matches_effect_and_static_outcomes() {
    use Rule::*;
    let c = Filter::Type(CardType::Creature);
    let l = Filter::Type(CardType::Land);
    let (you, z) = (
        CantAttackYou {
            what: gx_ir::rule::Attacked::Player,
            owner: false,
        },
        ManaCost::default(),
    );
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: c.clone(),
    };
    let tax = DeclareCost {
        act: Declared::Attack(Some(Attacked::Player)),
        cost: Cost {
            parts: vec![CostPart::Mana(z)],
        },
    };
    let (mb, mah) = (MustBeBlocked, MustAttackHostController);
    let mbm = MustBeBlockedByAllMatching(c.clone());
    let (bb, cb) = (BlockedBy(c.clone()), CantBlockMatching(c.clone()));
    let (pr, tx) = ("engine:player rule scope", "engine:combat tax scope");
    let tp = "engine:combat tax part";
    let au = AssignAsUnblocked { may: true };
    let co = Company {
        blocks: true,
        least: 1,
        most: None,
        others: Filter::Any,
    };
    let mut ncd = bs(NoCombatDamage, "NoCombatDamage/0", "no combat damage");
    ncd.4 = pr.into();
    let mut ota = bs(OnlyTheseAttack, "OnlyTheseAttack/0", "only these attack");
    ota.4 = pr.into();
    // An effect may keep one named creature from attacking its controller (CR 508.1c, 611.2c).
    let mut one_ban = rr(you, "attack where", "CantAttackYou/0");
    one_ban.1 = "CantAttackYou/0".into();
    let table: [Row; 95] = [
        plain(CantAttack, CANT_ATTACK),
        plain(CantBlock, CANT_BLOCK),
        plain(CantBeBlocked, CANT_BE_BLOCKED),
        rr(tax.clone(), "combat tax", tx),
        plain(MustAttack, MUST_ATTACK),
        plain(CantUntap, CANT_UNTAP),
        rr(NoMaxHandSize, "player rule", pr),
        rr(
            LoyaltyMay(gx_ir::rule::Loyalty::Twice, Filter::Any),
            "player rule",
            pr,
        ),
        rr(ExtraLands(1), "player rule", pr),
        rr(CantBeCaused(gx_ir::rule::Act::Discard, gx_ir::flow::CausedBy::Opponent, None), "player rule", pr),
        rr(Hexproof, "player rule", pr),
        rr(Shroud, "player rule", pr),
        rr(PlayerProtection(Filter::Any), "player rule", pr),
        eo(MustBeBlockedByAll, BLOCKED_BY_ALL, "lure", "LureRequire/0"),
        eo(mb, BE_BLOCKED, "combat req", "BeBlockedRequire/0"),
        eo(
            MustAttackThatCombat,
            THAT_COMBAT,
            "combat req",
            "engine:combat req scope",
        ),
        rr(mbm, "lure", "LureRequire/0"),
        rr(mah, "combat req", "AttackHostController/0"),
        rr(
            MustAttackOneOf(Filter::Player(Box::new(gx_ir::players::Quality::MostLife))),
            "combat req",
            "AttackHostController/0",
        ),
        one_ban,
        rr(
            CantAttackIf(l.clone()),
            "attack where",
            "CantAttackUnless/0",
        ),
        rr(CantAttackUnless(l), "attack where", "CantAttackUnless/0"),
        rr(AttackNearest, "attack where", "AttackNearest/0"),
        rr(
            AttackDespite {
                despite: gx_ir::rule::AttackBar::Sickness,
                whom: Filter::Any,
                walkers: true,
            },
            "attack where",
            "AttackDespite/0",
        ),
        rr(
            CantBlockUnless(Filter::Player(Box::new(gx_ir::players::Quality::Poisoned))),
            "attack where",
            "CantAttackUnless/1",
        ),
        eo(Goad, GOAD, "goad", "goad:GoadedBySource"),
        eo(
            TriggersAgain(Box::new(gx_ir::again::TriggersAgain {
                causes: Vec::new(),
                sources: Filter::Any,
                never: false,
                condition: None,
                granted: false,
            })),
            THAT_COMBAT,
            "trigger rule",
            "engine:trigger rule part",
        ),
        plain(IgnoreDefender, IGNORE_DEFENDER),
        plain(ToughnessDamage, TOUGHNESS_DAMAGE),
        plain(CantActivate, CANT_ACTIVATE),
        plain(CantMakeMana, CANT_MAKE_MANA),
        rr(MayExert, "combat req", "MayExert/0"),
        rr(MayEnlist, "combat req", "MayEnlist/0"),
        rr(CrewBonus(2), "player rule", pr),
        rr(SaddleBonus(2), "player rule", pr),
        rr(UntapEachOtherStep, "player rule", pr),
        rr(MayStayTapped, "player rule", pr),
        rr(CantBeCountered, "player rule", pr),
        rr(CantBeCounteredBySpells(0x06), "player rule", pr),
        rr(SpellsCantBeCountered(Filter::Any, true), "player rule", pr),
        rr(NextSpellFlash(Filter::Any), "player rule", pr),
        rr(NoLegendRule, "player rule", pr),
        rr(DamageStays, "player rule", pr),
        rr(KeepsAtZeroLoyalty, "player rule", pr),
        rr(PositivePower, "player rule", pr),
        rr(DespiteHexproofByAll, "player rule", pr),
        rr(NoWardTriggers, "player rule", pr),
        rr(CantPlayLands, "player rule", pr),
        rr(DecidesBlocks, "player rule", pr),
        rr(HandSizeBy(-1), "player rule", pr),
        rr(HandSizeIs(gx_ir::value::Value::Fixed(8)), "player rule", pr),
        // CR 115.1, 611.2a: an effect may say it of its one object, or of a live set (below).
        (
            CantBeTargeted(Filter::Spell),
            "CantBeTargeted/0".into(),
            "engine:target ban set of an effect".into(),
            Some("engine:player rule part".into()),
            pr.into(),
        ),
        rr(
            CantActivateSome(gx_ir::rule::Activated::NotMana, Filter::Any),
            "player rule",
            pr,
        ),
        rr(CantCrew, "player rule", pr),
        rr(CantBeamUp, "player rule", pr),
        rr(CrewsByToughness, "player rule", pr),
        rr(SaddlesByToughness, "player rule", pr),
        rr(StationsByToughness, "player rule", pr),
        rr(
            MustBeBlockedBy(c.clone()),
            "combat req",
            "BeBlockedRequire/2",
        ),
        rr(
            MustBeBlockedByTwo,
            "combat req",
            "engine:must be blocked by two alone",
        ),
        rr(
            MustBeBlockedByExactlyOne,
            "combat req",
            "BeBlockedRequire/3",
        ),
        rr(
            CantBeAttached(gx_ir::rule::Attachment::Aura),
            "player rule",
            pr,
        ),
        rr(DamageFloor(1), "player rule", pr),
        rr(ManaBecomes(None), "player rule", pr),
        rr(ManaCostsLife, "player rule", pr),
        rr(RadiationGainsLife, "player rule", pr),
        rr(SurveilMore(2), "player rule", pr),
        rr(
            RevealFirstDraw {
                own_turn: true,
                may: false,
            },
            "player rule",
            pr,
        ),
        rr(AttacksWithOne { you: true }, "player rule", pr),
        rr(PlotsTop(None), "player rule", pr),
        rr(AdditionalVote(true), "player rule", pr),
        rr(CantSearch, "player rule", pr),
        rr(CantBecomeMonarch, "player rule", pr),
        rr(DespiteHexproof, "player rule", pr),
        rr(KeepsAtZeroLife, "player rule", pr),
        rr(UntapLimit(1, Filter::Any), "player rule", pr),
        rr(
            CantBeRegenerated,
            "regeneration ban",
            "engine:regeneration ban part",
        ),
        // CR 614.17: an effect lays the rows of a given static on its objects, one or a set.
        (
            CantHappen(Happening::Untap),
            "BanStatic(0)".into(),
            "BanStatic(0)".into(),
            Some("engine:event ban part".into()),
            "engine:event ban part".into(),
        ),
        rr(FlashSpells(Filter::Any), "combat tax", tp),
        rr(CastFromGraveyard(Filter::Any), "combat tax", tp),
        bs(bb, "CantBeBlockedBy/0", "blocked by effect"),
        bs(MaxBlockers(1), "MaxBlockers/1", "max blockers effect"),
        br(cb, "cant block by effect", "CantBeBlockedBy/0"),
        br(MinBlockers(2), "min blockers not built", "MinBlockers/2"),
        br(BlockedOnlyByAll, "min blockers not built", "MinBlockers/255"),
        bs(BlockExtra(1), "BlockExtra/1", "block extra effect"),
        br(
            BlockExtraEach(gx_ir::value::Value::Count(Box::new(set.clone()))),
            "block extra by effect",
            "BlockExtra/0",
        ),
        br(co, "company by effect", "Company/1"),
        br(
            BlocksDespite(gx_ir::rule::AsThough::NoWalk(Some(4))),
            "blocks as though by effect",
            "Despite/4",
        ),
        bs(au, "AssignAsUnblocked/0", "as unblocked"),
        ncd,
        ota,
        (
            MustBlock,
            "BlockRequire/0".into(),
            "engine:must block effect set".into(),
            Some("engine:combat req part".into()),
            "BlockRequire/0".into(),
        ),
        (
            MustBlockObject(ObjRef::Source),
            "LureRequire/0".into(),
            "engine:must block object effect set".into(),
            Some("engine:combat req part".into()),
            "engine:combat req scope".into(),
        ),
        (
            MustAttackPlayer(PlayerRef::You),
            format!("Rule({ATTACK_PLAYER})"),
            "engine:attack player effect set".into(),
            Some("engine:combat req part".into()),
            "engine:combat req scope".into(),
        ),
    ];
    let (one, locked) = (Recipient::Target(0), Recipient::Objects(set.clone()));
    let live = Recipient::Live(set.clone());
    let mut seen = Vec::new();
    for (r, e1, es, rp, sr) in &table {
        let d = core::mem::discriminant(r);
        assert!(!seen.contains(&d), "dup {r:?}");
        seen.push(d);
        match r {
            CantAttack | CantBlock | CantBeBlocked | MustAttack | CantUntap | Goad | MayExert => {}
            MayEnlist => {}
            IgnoreDefender | ToughnessDamage | CantActivate | CantMakeMana => {}
            CrewBonus(_) | SaddleBonus(_)
            | Hexproof => {}
            Shroud | PlayerProtection(_) => {}
            NoMaxHandSize | ExtraLands(_) | UntapEachOtherStep | FlashSpells(_) => {}
            LoyaltyMay(..) | CantBlockUnless(_) | CantBeCaused(..) => {}
            MayStayTapped
            | CantBeCountered
            | CantBeCounteredBySpells(_)
            | NoLegendRule
            | DamageStays
            | KeepsAtZeroLoyalty
            | PositivePower
            | DespiteHexproofByAll
            | NoWardTriggers
            | DespiteHexproof
            | CantPlayLands
            | HandSizeBy(_)
            | HandSizeIs(_)
            | KeepsAtZeroLife
            | ManaBecomes(_)
            | ManaCostsLife
            | RadiationGainsLife
            | SurveilMore(_)
            | RevealFirstDraw { .. }
            | AttacksWithOne { .. }
            | PlotsTop(_)
            | AdditionalVote(_)
            | CantSearch
            | SearchTop(_)
            | CantBecomeMonarch
            | CantBeRegenerated
            | CantHappen(_)
            | TriggersAgain(_)
            | DecidesBlocks
            | NextSpellFlash(_)
            | NextSpell { .. }
            | SpellsCantBeCountered(..) => {}
            CantBeTargeted(_) | CantActivateSome(..) | CantCrew | CantBeamUp | CrewsByToughness
            | SaddlesByToughness | StationsByToughness | CantBeAttached(_) | DamageFloor(_)
            | UntapLimit(..) => {}
            CastFromGraveyard(_) | DeclareCost { .. } | MustBeBlockedByAll => {}
            MustBeBlocked
            | MustBeBlockedBy(_)
            | MustBeBlockedByTwo
            | MustBeBlockedByExactlyOne
            | MustBeBlockedByAllMatching(_)
            | MustAttackHostController
            | MustAttackOneOf(_)
            | AttackDespite { .. } => {}
            MustAttackThatCombat => {}
            CantAttackYou { .. }
            | CantAttackUnless(_)
            | AttackNearest
            | CantAttackIf(_)
            | BlockedBy(_)
            | MaxBlockers(_)
            | MaxAttackersOnSelf(_) => {}
            CantBlockMatching(_) | MinBlockers(_) | BlockedOnlyByAll | BlockExtra(_) | BlockExtraEach(_) | NoCombatDamage | OnlyTheseAttack => {}
            AssignAsUnblocked { .. } | Company { .. } | BlocksDespite(_) => {}
            MustBlock | MustBlockObject(_) | MustAttackPlayer(_) | CantPlayLandsFromHand => {}
        }
        assert_eq!(eff(r, one.clone()), *e1, "eff_one {r:?}");
        assert_eq!(eff(r, locked.clone()), *es, "eff_set {r:?}");
        if let Some(w) = rp {
            let p = rmod::part(r, &Scope::default()).map_or_else(|m| m, |p| format!("{:?}", p.op));
            assert_eq!(p, *w, "part {r:?}");
        }
        assert_eq!(st(r, IrScope::This, None), *sr, "static {r:?}");
    }
    let (be, al) = (BlockExtra(2), Some(StaticCond::SourceAttackingAlone));
    assert_eq!(st(&CantBeBlocked, IrScope::This, al), "CantBeBlockedBy/0");
    assert_eq!(st(&tax, IrScope::Objects(set), None), "AttackCost/0");
    assert_eq!(eff(&CantAttack, live.clone()), "Rule(1)");
    assert_eq!(eff(&MustBlock, live.clone()), "BlockRequire/0");
    let sacrificed = CantHappen(Happening::Sacrificed);
    assert_eq!(eff(&sacrificed, one.clone()), "engine:event ban effect");
    // CR 611.2c: it changes no characteristic, so what it is said of is read as a target is asked.
    let bars = CantBeTargeted(Filter::Spell);
    assert_eq!(eff(&bars, live), "CantBeTargeted/0");
    assert_eq!(
        eff(&MustBlockObject(ObjRef::Target(1)), one.clone()),
        "LureRequire/1"
    );
    let pair = || (eff(&be, one.clone()), st(&be, IrScope::This, None));
    assert_eq!(pair(), ("BlockExtra/2".into(), "BlockExtra/2".into()));
    gx_compile::toggle::with(Some("block-extra-effect-dropped"), || {
        assert_eq!(pair(), ("BlockExtra/0".into(), "BlockExtra/2".into()));
    });
}
