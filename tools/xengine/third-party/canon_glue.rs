//! The canonical policies' glue to the third-party engine: its requests to the plain records of
//! `canon_map.rs`, and the chosen record back to an engine answer. Compiled only inside that engine's
//! checkout on the quarantine box (it names the engine's API); everything it decides lives in
//! `canon_map.rs` and `canon.rs`, which the development machine tests.
//!
//! Canonical decisions: priority (pass, play land, cast, activate), each mana payment step, each creature's
//! attack declaration, the block pick list, each target (and the `DONE` record that declines the rest of a
//! variable count); a choice of cards, a scry or surveil, trigger order and a "you may" (`canon_choose.rs`). Every
//! other request is answered by the fixed policy's native answer and counted native (README, "Not yet
//! canonical").

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use third_party_engine::*;

use crate::canon::{self, REF_NONE, act, kind, seat_ref};
use crate::canon_map::*;
use crate::trace::ExceptionClass;
use crate::{GameStats, Policy, cost_of, find, first_filled, mana_ability, short_cost, special_cost_of, special_ordinal};

// Partner B's cost parts (`PayPart`) are not named by the engine crate this glue builds against, so what reads
// one is a macro, the part's type left to inference.

/// The part of a cost that takes permanents its payer chooses and taps them or takes them away ("Sacrifice a creature", "Tap
/// an untapped creature you control"): `PayParts::chosen_permanents`.
macro_rules! permanents_part {
    ($cost:expr) => {
        ($cost).parts.chosen_permanents()
    };
}

/// Whether object `$p` may pay `$part`, asked as `$asker`: what its filter says, and not the one object it excepts.
macro_rules! part_admits {
    ($q:expr, $asker:expr, $part:expr, $p:expr) => {{
        let (part, p) = (&$part, $p);
        part.except != Some(p) && part.filter.is_none_or(|f| f($q, $asker, p))
    }};
}

/// How many permanents a part takes: its number, one for an X not yet announced.
macro_rules! part_count {
    ($part:expr) => {{
        let part = &$part;
        if part.x { 1 } else { part.n }
    }};
}

/// Normalizes one entry of `BlockRequirements::capacities` to `(blocker, max_attackers)`.
trait BlockCapEntry {
    fn block_cap(self) -> (ObjectId, u32);
}
impl BlockCapEntry for &(ObjectId, u32) { fn block_cap(self) -> (ObjectId, u32) { *self } }
impl BlockCapEntry for &(ObjectId, u16) { fn block_cap(self) -> (ObjectId, u32) { (self.0, u32::from(self.1)) } }
impl BlockCapEntry for &(ObjectId, u8) { fn block_cap(self) -> (ObjectId, u32) { (self.0, u32::from(self.1)) } }
impl BlockCapEntry for &(ObjectId, usize) { fn block_cap(self) -> (ObjectId, u32) { (self.0, u32::try_from(self.1).unwrap_or(u32::MAX)) } }
impl BlockCapEntry for &(ObjectId, Option<u32>) { fn block_cap(self) -> (ObjectId, u32) { (self.0, self.1.unwrap_or(u32::MAX)) } }
impl BlockCapEntry for &(ObjectId, Option<usize>) { fn block_cap(self) -> (ObjectId, u32) { (self.0, self.1.map_or(u32::MAX, |n| u32::try_from(n).unwrap_or(u32::MAX))) } }
impl BlockCapEntry for (&ObjectId, &u32) { fn block_cap(self) -> (ObjectId, u32) { (*self.0, *self.1) } }
impl BlockCapEntry for (&ObjectId, &u16) { fn block_cap(self) -> (ObjectId, u32) { (*self.0, u32::from(*self.1)) } }
impl BlockCapEntry for (&ObjectId, &u8) { fn block_cap(self) -> (ObjectId, u32) { (*self.0, u32::from(*self.1)) } }
impl BlockCapEntry for (&ObjectId, &usize) { fn block_cap(self) -> (ObjectId, u32) { (*self.0, u32::try_from(*self.1).unwrap_or(u32::MAX)) } }
impl BlockCapEntry for (&ObjectId, &Option<u32>) { fn block_cap(self) -> (ObjectId, u32) { (*self.0, self.1.unwrap_or(u32::MAX)) } }
impl BlockCapEntry for (&ObjectId, &Option<usize>) { fn block_cap(self) -> (ObjectId, u32) { (*self.0, self.1.map_or(u32::MAX, |n| u32::try_from(n).unwrap_or(u32::MAX))) } }

/// The most answers [`payment_found`] tries for one play.
const MOST_TRIED: usize = 300;

/// The most answers it tries in one game: past them a play left out is written as not shown, and the game goes on.
const MOST_TRIED_IN_GAME: usize = 10_000;

/// The most `X` the glue offers; far beyond what any hand pays.
const MAX_X: u32 = 30;

/// Added to an ability's index in the cache of yields for what one tap adds together with the triggers it sets off.
const TAPPED_FOR_MORE: usize = 1 << 16;

/// The `produces` bit of a mana's index (`W, U, B, R, G`, then colorless); ASSUMPTION A4: `Mana`'s
/// discriminants run that way.
fn bit(i: usize) -> u8 {
    if i < 6 { 1 << i } else { 0 }
}

/// ASSUMPTION A5: `Obj::owner` is the owner's `PlayerId`. The one place an owner is read.
pub(crate) fn owner_of(game: &Game, id: ObjectId) -> Option<u8> {
    game.state.objects.get(id.index()).map(|o| o.owner.0)
}

/// Whether `id` is currently a creature on the battlefield (`canon.rs`, grain rule 2a).
/// Partner B's card types as the BotView's type bits (`canon::view_types`, CR 205.2a); kindred has no bit.
fn view_type_bits(t: TypeSet) -> u8 {
    use canon::view_types as v;
    let map = [
        (CardType::Land, v::LAND),
        (CardType::Creature, v::CREATURE),
        (CardType::Artifact, v::ARTIFACT),
        (CardType::Enchantment, v::ENCHANTMENT),
        (CardType::Planeswalker, v::PLANESWALKER),
        (CardType::Instant, v::INSTANT),
        (CardType::Sorcery, v::SORCERY),
        (CardType::Battle, v::BATTLE),
    ];
    map.iter().filter(|(c, _)| t.has(*c)).fold(0, |a, (_, b)| a | b)
}

fn is_creature(game: &Game, id: ObjectId) -> bool {
    game.state.zone(Zone::BATTLEFIELD).contains(&id) && game.chars(id).types.has(CardType::Creature)
}

/// The mana one tap of a mana ability can make: one bit per color, and `COLORLESS` for `{C}`. A source that
/// makes more than one mana is modeled one tap at a time: a `PaySource` is one mana per tap, and the payment
/// rule taps a permanent once (README, "Payment rule").
fn produces(a: &ActivatedDef) -> u8 {
    let mut m = 0u8;
    for mana in Mana::ALL {
        if a.adds.0[mana as usize] > 0 {
            m |= bit(mana as usize);
        }
    }
    if a.adds_any > 0 {
        m |= 0b1_1111;
    }
    m
}

/// The cost as the rule's `Owed` with its flex symbols left out, and those symbols as gaussian's flex pips
/// (hybrid, `{2/c}`, Phyrexian; `canon_map::Flex`), which `flex_split` turns into owed mana and life. `None` for
/// any symbol the canonical rule does not pay (F1): hybrid Phyrexian, a hybrid with `{C}`, `{X}` (unless `x`
/// gives its number) and snow. `symbols` is indexed `W, U, B, R, G, colorless` (ASSUMPTION A4), so a `{C}`
/// symbol is the cost's sixth and is never dropped.
fn owed(cost: &ManaCost, x: Option<u32>) -> Option<(Owed, Vec<Flex>)> {
    let odd = cost.hybrid_phyrexian.iter().any(|&n| n > 0) || (cost.x > 0 && x.is_none()) || cost.snow > 0;
    if odd {
        return None;
    }
    let mut colored = [0u8; 5];
    for (i, c) in colored.iter_mut().enumerate() {
        *c = cost.symbols[i] as u8;
    }
    let mut flex = Vec::new();
    for (a, b) in cost.hybrid.iter() {
        let (a, b) = (a as usize, b as usize);
        if a >= 5 || b >= 5 {
            return None;
        }
        flex.push(Flex::hybrid(a, b));
    }
    for c in 0..5 {
        flex.extend((0..cost.twobrid[c]).map(|_| Flex::Two(c)));
    }
    for c in 0..5 {
        flex.extend((0..cost.phyrexian[c]).map(|_| Flex::Phyrexian(c)));
    }
    let generic = cost.generic as u32 + u32::from(cost.x) * x.unwrap_or(0);
    Some((Owed { colored, colorless: cost.symbols[5] as u8, generic }, flex))
}

/// The cost split as gaussian splits it (`flex_split`): the mana owed and the life, or `None` when outside the
/// rule or no split pays from `srcs` and the seat's life.
fn split(game: &Game, me: PlayerId, cost: &ManaCost, x: Option<u32>, srcs: &[PaySource]) -> Option<Option<(Owed, u32)>> {
    split_ways(game, me, &[cost], x, srcs).map(|r| r.map(|(o, l, _)| (o, l)))
}

/// `split` of costs paid together, with the way each flex symbol took (`canon_map::flex_split_ways`; none for a cost without any).
fn split_ways(game: &Game, me: PlayerId, costs: &[&ManaCost], x: Option<u32>, srcs: &[PaySource]) -> Option<Option<(Owed, u32, Vec<u8>)>> {
    let (mut base, mut flex) = (Owed { colored: [0; 5], colorless: 0, generic: 0 }, Vec::new());
    for (i, cost) in costs.iter().enumerate() {
        let (o, f) = owed(cost, if i == 0 { x } else { Some(0) })?;
        for c in 0..5 {
            base.colored[c] += o.colored[c];
        }
        base.colorless += o.colorless;
        base.generic += o.generic;
        flex.extend(f);
    }
    let have = game.state.players.get(usize::from(me.0)).map_or(0, |pl| i64::from(pl.life));
    Some(if flex.is_empty() { plan_payment(&base, srcs).map(|_| (base, 0, Vec::new())) } else { flex_split_ways(&base, &flex, srcs, have) })
}

/// The land types a "you may reveal a ... card from your hand" entry names (`["Swamp", "Forest"]`), read off
/// the card's text; `None` for any other text.
fn reveal_types(text: &str) -> Option<Vec<&str>> {
    let rest = text.split_once("you may reveal a")?.1;
    let rest = rest.strip_prefix('n').unwrap_or(rest).trim_start();
    let (names, tail) = rest.split_once(" card from your hand")?;
    tail.contains("enters tapped").then(|| names.split(" or ").map(str::trim).collect())
}

/// The way of a non-modal card's either-or additional cost gaussian takes without asking: the first listed
/// (`canon_may.rs`: "a leader takes ... the first way listed").
const NO_EXTRA_MODE: u8 = 0;

/// The mana mana ability `a` adds, and the mana its cost spends.
fn mana_added(a: &ActivatedDef) -> u32 {
    a.adds.0.iter().map(|&n| u32::from(n)).sum::<u32>() + u32::from(a.adds_any)
}

fn mana_spent(a: &ActivatedDef) -> u32 {
    let m = &a.cost.mana;
    m.generic + m.symbols.iter().sum::<u32>() + m.hybrid.iter().count() as u32 + m.twobrid.iter().sum::<u32>() + m.phyrexian.iter().sum::<u32>()
}

/// Whether `o` is a mana ability that taps its own permanent and does not sacrifice it.
fn taps_only(game: &Game, o: &ActionOption) -> bool {
    mana_ability(game, o).is_some_and(|a| a.cost.taps() && !a.cost.sacrifices_self())
}

/// What a payment is for, as a restriction on mana reads it (CR 106.6): the kind of action and its source.
type PayFor = Option<(ActionKind, ObjectId)>;

/// The purpose of option `o`: `None` for anything but a cast or an activation, a special action included.
fn purpose_of_option(game: &Game, o: &ActionOption) -> PayFor {
    let s = o.source.filter(|_| matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility))?;
    let special = o.kind == ActionKind::ActivateAbility && game.chars(s).abilities().nth(o.index as usize).is_some_and(|a| special_ordinal(game, a).is_some());
    (!special).then_some((o.kind, s))
}

/// Whether the mana source option `q` may pay for `purpose` (CR 106.6). The restrictions that read card types,
/// subtypes and source types are asked of the engine's own `may_pay` with the payment's characteristics (a
/// "Dragon creature spell" and "abilities of artifact sources" included); many others are riders (the spell gains
/// haste, cannot be countered) and limit nothing, and the rest are read by name.
fn restriction_admits(game: &Game, q: &ActionOption, purpose: PayFor) -> bool {
    let Some(r) = q.restriction else { return true };
    // Neither a spell nor an ability (turning a permanent face up, CR 116.2): mana kept for those does not pay.
    let Some((kind, s)) = purpose else { return r.may_pay(&ManaPayment::Other { x_cost: false }) };
    let name = format!("{r:?}");
    let chars = game.chars(s);
    let typed = ["Subtypes(", "Spells(", "Abilities(", "SpellsOrAbilities(", "NonSpells(", "NotNonartifactSpells"].iter().any(|p| name.starts_with(p));
    // "Of the chosen type" mana of an ability option names no type yet (CR 205.3m): not read here.
    if typed && !name.contains("chosen: true") {
        let payment = match kind {
            ActionKind::CastSpell => ManaPayment::Spell {
                types: chars.types,
                subtypes: chars.subtypes,
                colors: chars.colors,
                x_cost: false,
                legendary: false,
                mana_value: 0,
                x: false,
                from: ZoneKind::Hand,
                commander: false,
                card: s,
                face_down: false,
            },
            _ => ManaPayment::Ability {
                source: chars.types,
                subtypes: chars.subtypes,
                on_battlefield: game.state.zone(Zone::BATTLEFIELD).contains(&s),
                equip: false,
                colors: chars.colors,
                x_cost: false,
            },
        };
        return r.may_pay(&payment);
    }
    let spells = name.contains("Spell");
    let abilities = name.contains("Abilit");
    match kind {
        ActionKind::CastSpell => {
            if abilities && !spells {
                return false;
            }
            // Mana spent "only to cast colorless spells" (CR 105.2c, 106.6) pays no spell that has a color.
            if name.contains("Colorless") && chars.colors.0 != 0 {
                return false;
            }
            let t = chars.types;
            let typed = [("rtifact", CardType::Artifact), ("Instant", CardType::Instant), ("Sorcery", CardType::Sorcery), ("Creature", CardType::Creature)];
            let named: Vec<CardType> = typed.iter().filter(|(w, _)| name.contains(w)).map(|&(_, c)| c).collect();
            named.is_empty() || named.iter().any(|&c| t.has(c))
        }
        ActionKind::ActivateAbility => !(spells && !abilities),
        _ => true,
    }
}

/// Whether the mana of option `q`, which does not pay for `purpose`, pays the cost of every mana ability in `options`
/// that costs mana (CR 106.6: that cost is an ability's).
fn pays_filters(game: &Game, q: &ActionOption, options: &[ActionOption]) -> bool {
    let mut filters = options.iter().filter(|f| is_costed(game, f)).filter_map(|f| f.source).peekable();
    filters.peek().is_some() && filters.all(|f| restriction_admits(game, q, Some((ActionKind::ActivateAbility, f))))
}

/// Whether payment source `(s, o)` taps its own permanent (CR 602.2b, 601.2g-h).
fn source_taps_self(game: &Game, s: &PaySource, o: Option<&ActionOption>) -> bool {
    match (o, o.and_then(|o| mana_ability(game, o))) {
        (Some(_), Some(a)) => a.cost.taps(),
        (Some(o), None) => o.kind == ActionKind::TapToPay,
        (None, _) => s.source != POOL_REF,
    }
}

/// Whether option `q` is a mana ability whose cost sacrifices other permanents.
fn sacs_other(game: &Game, q: &ActionOption) -> bool {
    mana_ability(game, q).is_some_and(|a| permanents_part!(&a.cost).is_some() && q.source.is_some_and(|s| sacrifices_another(game, s, a)))
}

/// Whether the mana of option `q` pays a cost that is no cast's and no activation's (an unless payment as something
/// resolves, CR 106.6, 118.12): mana that only casts spells or activates abilities does not, and mana whose
/// restriction admits such a payment does (CR 608.2d).
fn pays_anything(game: &Game, q: &ActionOption) -> bool {
    !q.pays_nothing && restriction_admits(game, q, None)
}

/// What the seat may spend as though it were another kind of mana for `purpose` (CR 609.4b): a static ability of
/// a permanent on the battlefield ("you can spend mana of any type to cast creature spells"). `Some(true)` any
/// type, `Some(false)` any colour, `None` neither.
fn spend_any(game: &Game, me: PlayerId, purpose: PayFor) -> Option<bool> {
    let (kind, s) = purpose?;
    let chars = game.chars(s);
    // An activation is asked with the ability's instance (CR 113.2c); `PayFor` does not say which ability, so the
    // source's first, which no rule partner B prints reads past whose abilities they are.
    let first = chars.abilities().next().map(|ab| game.cards.instance_of(&game.state, s, None, ab));
    let purpose = match (kind, first) {
        (ActionKind::CastSpell, _) => SpendingFor::Casting,
        (_, Some(instance)) => SpendingFor::Activating(
            ManaPayment::Ability {
                source: chars.types,
                subtypes: chars.subtypes,
                on_battlefield: game.state.zone(Zone::BATTLEFIELD).contains(&s),
                equip: false,
                colors: chars.colors,
                x_cost: false,
            },
            instance,
        ),
        (_, None) => SpendingFor::Other,
    };
    let spending = SpendingAsked { player: me, source: Some(s), purpose };
    let q: &dyn Query = game;
    let mut best = AnyMana::No;
    for &c in game.state.zone(Zone::BATTLEFIELD) {
        let obj = game.state.obj(c);
        for (k, rule) in game.cards.get(obj.card).spend_any_mana.iter().enumerate() {
            let asker = Asker::rule(&game.cards, &game.state, c, obj.controller, None, obj.card, RuleList::SpendAnyMana, k);
            best = best.max(rule(q, &asker, &spending));
        }
    }
    match best {
        AnyMana::No => None,
        AnyMana::Color => Some(false),
        AnyMana::Type => Some(true),
    }
}

/// A cast's or an activation's mana cost with the cost changes that apply before its targets are known (CR 601.2f,
/// 602.2b): the card's own ("costs {1} less for each artifact you control"; an ability's "this ability costs {1}
/// less to activate for each Island you control") and those of permanents on the battlefield. A change that reads
/// the targets sees none.
fn changed_cost(game: &Game, me: PlayerId, o: &ActionOption, mut cost: ManaCost) -> ManaCost {
    let Some(s) = o.source.filter(|_| matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility)) else { return cost };
    // A change that reads the targets ("costs {3} less if it targets a tapped creature") is read with each
    // candidate target in turn; the cheapest total is the one a caster can reach (CR 601.2c, 601.2f).
    let mut best = changed_with(game, me, o, s, cost, &[]);
    for t in o.target_candidates.iter().take(32) {
        let c = changed_with(game, me, o, s, cost, &[*t]);
        if total_of(&c) < total_of(&best) {
            best = c;
        }
    }
    best
}

fn total_of(c: &ManaCost) -> u32 {
    c.generic + c.symbols.iter().sum::<u32>()
}

fn changed_with(game: &Game, me: PlayerId, o: &ActionOption, s: ObjectId, mut cost: ManaCost, targets: &[Target]) -> ManaCost {
    let q: &dyn Query = game;
    let mut deltas = Vec::new();
    let costed = if o.kind == ActionKind::CastSpell {
        for f in game.cards.get(game.state.obj(s).card).own_cost_changes {
            deltas.push(f(q, s, me, Costed::Spell(s), targets));
        }
        Costed::Spell(s)
    } else {
        let Some(ability) = game.chars(s).abilities().nth(o.index as usize) else { return cost };
        let costed = Costed::Ability(s, ability, None);
        if let AbilityDef::Activated(a) = game.cards.ability(ability)
            && let Some(f) = a.cost_change
        {
            deltas.push(f(q, &Asker::ability(s, me, game.cards.instance_of(&game.state, s, None, ability), None), costed, targets));
        }
        costed
    };
    for &c in game.state.zone(Zone::BATTLEFIELD) {
        for f in game.cards.get(game.state.obj(c).card).cost_changes {
            deltas.push(f(q, c, me, costed, targets));
        }
    }
    for d in deltas {
        cost.generic += d.more.generic;
        for i in 0..6 {
            cost.symbols[i] += d.more.symbols[i];
        }
        cost.generic = cost.generic.saturating_sub(d.less.generic);
        for i in 0..5 {
            cost.symbols[i] = cost.symbols[i].saturating_sub(d.less.symbols[i] + d.less_colored[i]);
        }
    }
    cost
}

/// The first step of the rule's whole plan for `owed` (`canon_map::plan_payment`, grain rule 2).
fn first_step(owed: &Owed, srcs: &[PaySource]) -> Pick {
    match plan_payment(owed, srcs) {
        Some(steps) => steps.first().map_or(Pick::Done, |&(i, sym)| Pick::Source(i, sym)),
        None => Pick::Short,
    }
}

/// Whether option `o` is a mana ability that sacrifices a permanent, its own or another.
fn sacrifices(game: &Game, o: &ActionOption) -> bool {
    mana_ability(game, o).is_some_and(|a| a.cost.sacrifices_self() || o.source.is_some_and(|s| sacrifices_another(game, s, a)))
}

/// Whether the `{T}` of ability `a` of `s` cannot be paid: a creature that has not been under its controller's
/// control since their turn began (CR 302.6, 107.5). This engine lists such a mana ability.
fn summoning_sick_tap(game: &Game, s: ObjectId, a: &ActivatedDef) -> bool {
    a.cost.taps() && is_creature(game, s) && summoning_sick(&game.cards, &game.state, &game.log, s)
}

/// Whether mana option `q` has a cost that sacrifices a permanent, and the only permanents it could sacrifice are
/// the object whose own ability `o` activates and sacrifices as its cost (CR 601.2g-h, 602.2b, 701.21a): a
/// permanent is not sacrificed twice, so `q` is no source for `o`.
fn sacrifices_activated(game: &Game, me: PlayerId, q: &ActionOption, o: &ActionOption) -> bool {
    let (Some(active), Some(qs)) = (o.source.filter(|_| o.kind == ActionKind::ActivateAbility), q.source) else { return false };
    let own = sacrifices_itself(game, o);
    let Some(a) = mana_ability(game, q) else { return false };
    // The other way round: `o` sacrifices a permanent of its controller's choice, and `q` would use up the only one.
    let taken = a.cost.sacrifices_self()
        && game.chars(active).abilities().nth(o.index as usize).is_some_and(
            |ab| matches!(game.cards.ability(ab), AbilityDef::Activated(d) if sacrifices_another(game, active, d) && activations(game, me, d, active, Some(qs)) == 0),
        );
    taken || (own && ((a.cost.sacrifices_self() && qs == active) || (sacrifices_another(game, qs, a) && activations(game, me, a, qs, Some(active)) == 0) || forages_only(game, me, a, active)))
}

/// Whether mana ability `a` costs a forage `me` could pay with nothing but `but` (CR 701.61a).
fn forages_only(game: &Game, me: PlayerId, a: &ActivatedDef, but: ObjectId) -> bool {
    if !crate::canon_map::forages_for_mana(a.text) {
        return false;
    }
    let card = |o: ObjectId| game.cards.get(game.state.obj(o).card);
    let food = |&&p: &&ObjectId| p != but && game.state.obj(p).controller == me && format!("{:?}", card(p).subtypes).contains("Food");
    let foods = game.state.zone(Zone::BATTLEFIELD).iter().filter(food).count();
    !crate::canon_map::can_forage(foods, game.state.zone(Zone::graveyard(me)).len())
}

/// Whether ability `a` of `source` costs the sacrifice of a permanent its controller chooses. Partner B marks a cost that
/// taps other permanents the same way, so the text tells them apart (`canon_map::taps_untapped`).
fn sacrifices_another(game: &Game, source: ObjectId, a: &ActivatedDef) -> bool {
    permanents_part!(&a.cost).is_some_and(|pc| pc.rule.does.sacrifices()) && !taps_untapped(game.cards.get(game.state.obj(source).card).text)
}

/// The asker of ability `a` of `source`, controlled by `me`: the ability as `source` has it (CR 113.2c), found by its
/// definition among `source`'s abilities; the spell `source` where none is it.
pub(crate) fn ability_asker(game: &Game, source: ObjectId, me: PlayerId, a: &ActivatedDef) -> Asker {
    let found = game.chars(source).abilities().find(|&ab| matches!(game.cards.ability(ab), AbilityDef::Activated(d) if std::ptr::eq(d, a)));
    match found {
        Some(ab) => Asker::ability(source, me, game.cards.instance_of(&game.state, source, None, ab), None),
        None => Asker::spell(source, me),
    }
}

/// Whether option `q` is a mana ability whose cost taps other permanents ("Tap N untapped creatures you control").
fn taps_other(game: &Game, q: &ActionOption) -> bool {
    mana_ability(game, q).is_some_and(|a| permanents_part!(&a.cost).is_some() && q.source.is_some_and(|s| !sacrifices_another(game, s, a)))
}

/// How often `me` can pay the permanents `a`, a mana ability of `source`, sacrifices or taps ("Sacrifice a creature:
/// Add one mana of any color", CR 605.1a), `but` left aside; once when it taps or sacrifices its own permanent too.
fn activations(game: &Game, me: PlayerId, a: &ActivatedDef, source: ObjectId, but: Option<ObjectId>) -> u32 {
    let Some(pc) = permanents_part!(&a.cost) else { return 1 };
    let n = payers(game, me, a, source, but).len() as u32 / part_count!(&pc).max(1);
    if a.cost.taps() || a.cost.sacrifices_self() { n.min(1) } else { n }
}

/// The permanents that can pay the sacrifice or tap `a`, an ability of `source`, asks of `me`, `but` left aside.
fn payers(game: &Game, me: PlayerId, a: &ActivatedDef, source: ObjectId, but: Option<ObjectId>) -> Vec<ObjectId> {
    let Some(pc) = permanents_part!(&a.cost) else { return Vec::new() };
    let asker = ability_asker(game, source, me, a);
    let query: &dyn Query = game;
    let sacrificed = sacrifices_another(game, source, a);
    game.state
        .zone(Zone::BATTLEFIELD)
        .iter()
        .copied()
        .filter(|&p| Some(p) != but && game.state.obj(p).controller == me && (sacrificed || !game.state.obj(p).tapped) && part_admits!(query, &asker, &pc, p))
        .collect()
}

/// Whether the activation condition of `a`, an ability of `source`, holds now (true for none).
fn condition_holds(game: &Game, me: PlayerId, source: Option<ObjectId>, a: &ActivatedDef) -> bool {
    a.condition.is_none_or(|c| source.is_some_and(|s| c(game, &ability_asker(game, s, me, a))))
}

/// The mana `a` surely adds in one payment net of its mana cost: its stated yield, one where its condition does not
/// hold now (a land that adds two only beside two others), as often as the permanents it sacrifices or taps allow.
fn multi_units(game: &Game, me: PlayerId, source: Option<ObjectId>, a: &ActivatedDef) -> u32 {
    let net = mana_added(a).saturating_sub(mana_spent(a));
    // An activation condition that holds now ("activate only if you control five or more lands") stands between
    // nothing and the yield (CR 605.1a, 602.5b).
    if !condition_holds(game, me, source, a) {
        return net.min(1);
    }
    source.map_or(net, |s| net * activations(game, me, a, s, None))
}

/// The units of a mana ability of no mana cost that states mana of two or more kinds, a colour bit each, as often as it
/// can be activated; `None` for any other, or where its condition does not hold now.
fn mixed_units(game: &Game, me: PlayerId, source: Option<ObjectId>, a: &ActivatedDef) -> Option<Vec<u8>> {
    let adds: Vec<u32> = a.adds.0.iter().map(|&n| u32::from(n)).collect();
    if a.adds_any > 0 || mana_spent(a) > 0 || !condition_holds(game, me, source, a) {
        return None;
    }
    stated_units(&adds, source.map_or(1, |s| activations(game, me, a, s, None)))
}

/// What a counted yield ("Add {G} for each creature you control", CR 106.1) makes for `me` now: the units and
/// the colour bit of its symbol. `None` when the card states no count this reads.
fn counted_yield(game: &Game, me: PlayerId, text: &str) -> Option<(u32, u8)> {
    let (head, rest) = text.split_once(" for each ")?;
    let sym = head.rsplit_once("Add {")?.1.split('}').next()?;
    let made = match sym {
        "W" => bit(0),
        "U" => bit(1),
        "B" => bit(2),
        "R" => bit(3),
        "G" => bit(4),
        "C" => COLORLESS,
        _ => return None,
    };
    let (noun, mine) = counted_noun(rest)?;
    let ty = match noun {
        "creature" => Some(CardType::Creature),
        "artifact" => Some(CardType::Artifact),
        "land" => Some(CardType::Land),
        "enchantment" => Some(CardType::Enchantment),
        _ => None,
    };
    let n = game
        .state
        .zone(Zone::BATTLEFIELD)
        .iter()
        .filter(|&&c| !mine || game.state.obj(c).controller == me)
        .filter(|&&c| match ty {
            Some(t) => game.chars(c).types.has(t),
            None => format!("{:?}", game.cards.get(game.state.obj(c).card).subtypes).contains(noun),
        })
        .count() as u32;
    Some((n, made))
}

/// Whether declining the unless payment `request` of `source` asks the same player for a second way to make it, which
/// can be paid ("unless that player pays {1} or 1 life"), on a copy of the game. A new payment after the loss is none.
fn asks_second_way(game: &Game, request: &Request, source: ObjectId, options: &[ActionOption]) -> bool {
    let Some(no) = find(options, ActionKind::DeclineCost) else { return false };
    let mut copy = game.clone();
    if copy.answer(request.id, request.player, Answer::Act(Action::of(no))).is_err() || copy.state.player(request.player).life != game.state.player(request.player).life {
        return false;
    }
    copy.pending().is_some_and(|r| {
        r.player == request.player && matches!(&r.kind, RequestKind::UnlessPays { source: s, options, .. } if *s == source && find(options, ActionKind::PayCost).is_some())
    })
}

/// The types of mana `request` asks to choose one of ("one mana of any type that a land you control could produce", CR
/// 106.7): each mode with its `produces` bit; `None` for any other request.
fn type_asked(request: &Request) -> Option<Vec<(u8, u8)>> {
    let RequestKind::ChooseModes { modes, eligible, .. } = &request.kind else { return None };
    let bits = eligible.iter().map(|&i| match modes.get(usize::from(i)) {
        Some(Label::ManaType(m)) => Some((i, bit(*m as usize))),
        _ => None,
    });
    bits.collect::<Option<Vec<_>>>().filter(|b| !b.is_empty())
}

/// What mana option `o` adds to the pool, a colour bit per unit, read off a copy of the game that activates it. `None`
/// where the copy asks for something else next (a cost to choose), the mana is restricted (no part of the pool row), or
/// the activation ends the payment, so that its mana is spent already.
fn probed_yield(game: &Game, me: PlayerId, o: &ActionOption) -> Option<Vec<u8>> {
    let now = game.pending()?;
    let read = |action: Action| {
        let mut copy = game.clone();
        copy.answer(now.id, me, Answer::Act(action)).ok()?;
        let mut chosen_pool = [0u32; 6];
        let mut chosen_units = Vec::new();
        for _ in 0..8 {
            let Some(r) = copy.pending().filter(|r| r.player == me) else { break };
            if let Some(types) = type_asked(r) {
                let id = r.id;
                let mask = types.iter().fold(0u8, |m, t| m | t.1);
                let fi = types[0].1.trailing_zeros() as usize;
                let prev = floats(&copy, me);
                copy.answer(id, me, Answer::Modes(vec![types[0].0])).ok()?;
                let next = floats(&copy, me);
                if fi < 6 {
                    let d = next[fi].saturating_sub(prev[fi]);
                    chosen_pool[fi] += d;
                    chosen_units.extend(std::iter::repeat_n(mask, d as usize));
                }
            } else if let RequestKind::ChooseColors { choices, count, .. } = &r.kind {
                let (id, choices, count) = (r.id, *choices, *count);
                let first = choices.iter().next()?;
                let mask = choices.iter().fold(0u8, |m, c| m | bit(c as usize));
                let fi = first as usize;
                let prev = floats(&copy, me);
                copy.answer(id, me, Answer::Colors((0..count).map(|_| first).collect())).ok()?;
                let next = floats(&copy, me);
                if fi < 6 {
                    let d = next[fi].saturating_sub(prev[fi]).min(count);
                    chosen_pool[fi] += d;
                    chosen_units.extend(std::iter::repeat_n(mask, d as usize));
                }
            } else {
                break;
            }
        }
        let next = copy.pending()?;
        if o.restriction.is_some() || next.player != me || std::mem::discriminant(&next.kind) != std::mem::discriminant(&now.kind) {
            return None;
        }
        let (before, after) = (floats(game, me), floats(&copy, me));
        let mut units: Vec<u8> = (0..6)
            .flat_map(|i| std::iter::repeat_n(bit(i), after[i].saturating_sub(before[i].saturating_add(chosen_pool[i])) as usize))
            .collect();
        units.extend(chosen_units);
        Some(units)
    };
    if o.color_choices.iter().count() < 2
        && let Some(units) = read(mana_action(o, None))
    {
        return Some(units);
    }
    // An ability that asks for one colour first and adds several of it: the units of any colour it takes.
    let each: Vec<Vec<u8>> = o.color_choices.iter().filter_map(|c| read(mana_action(o, Some(c as usize)))).collect();
    combine_color_yields(&each)
}

/// How often the player can take option `o` of the pending request one time after another, at least once: counted on a
/// copy of the game that takes it (`want` its colour) until it is not on offer.
fn uses_on_a_copy(game: &Game, me: PlayerId, o: &ActionOption, want: Option<usize>) -> u32 {
    const MOST: u32 = 20;
    let same = |q: &ActionOption| (q.kind, q.source, q.index, q.mana.map(|m| m as usize)) == (o.kind, o.source, o.index, o.mana.map(|m| m as usize));
    let mut copy = game.clone();
    let mut n = 0;
    while n < MOST {
        let Some(now) = copy.pending().filter(|r| r.player == me) else { break };
        let (RequestKind::Priority { options } | RequestKind::PayCosts { options, .. }) = &now.kind else { break };
        if !options.iter().any(same) {
            break;
        }
        let id = now.id;
        let action = if o.kind == ActionKind::ActivateAbility { mana_action(o, want) } else { Action::of(o) };
        if copy.answer(id, me, Answer::Act(action)).is_err() {
            break;
        }
        n += 1;
    }
    n.max(1)
}

/// Whether a permanent on the battlefield adds mana whenever another is tapped for some, or one of `me`'s
/// adds mana when one is sacrificed (CR 605.1b, 106.12a).
fn more_for_a_tap(game: &Game, me: PlayerId) -> bool {
    game.state.zone(Zone::BATTLEFIELD).iter().any(|&c| {
        let obj = game.state.obj(c);
        let text = game.cards.get(obj.card).text;
        let own = obj.controller == me;
        taps_add_more_for(text, own) || (own && !sacrifice_adds(text).is_empty())
    })
}

/// The units a source that sacrifices itself for its printed mana makes with the "sacrifice" listeners of `me` it sets
/// off (CR 605.1b, 605.4a): its own mana, then each listener's (a copy cannot show them: the payment it ends is paid).
/// `None` where no listener hears it, or its own mana is not printed.
fn sacrificed_yield(game: &Game, me: PlayerId, source: ObjectId) -> Option<Vec<u8>> {
    let text = |id: ObjectId| game.cards.get(game.state.obj(id).card).text;
    let chars = game.chars(source);
    let mut units = printed_yield(text(source))?;
    let own = units.len();
    for &c in game.state.zone(Zone::BATTLEFIELD) {
        if game.state.obj(c).controller != me {
            continue;
        }
        for (noun, another, made) in sacrifice_adds(text(c)) {
            let hears = match noun {
                "artifact" => chars.types.has(CardType::Artifact),
                "creature" => chars.types.has(CardType::Creature),
                "land" => chars.types.has(CardType::Land),
                "permanent" => true,
                _ => false,
            };
            if hears && !(another && c == source) {
                units.extend(made);
            }
        }
    }
    (units.len() > own).then_some(units)
}

/// Whether mana ability `a` adds more mana than its cost spends.
fn adds_more_than_it_costs(a: &ActivatedDef) -> bool {
    let spent = mana_spent(a);
    spent == 0 || mana_added(a) > spent
}

/// What a mana ability that costs mana, and besides at most its own tap or sacrifice, costs (a cost for each half of a
/// lone hybrid symbol, the one printed first first, CR 107.4e) and makes; `None` for any other, one with a Phyrexian cost
/// or a yield that is no constant, no choice of colours (`combined_yield`) and no count of the board ("Add {G} for each
/// land you control", read as `counted_yield` reads it now, CR 605.3b, 608.2h; a count of none adds none) included.
fn costed_parts(game: &Game, q: &ActionOption, a: &ActivatedDef) -> Option<(Vec<Owed>, Vec<u8>)> {
    if permanents_part!(&a.cost).is_some() || mana_spent(a) == 0 {
        return None;
    }
    let (cost, flex) = owed(&a.cost.mana, Some(0))?;
    let costs = match flex[..] {
        [] => vec![cost],
        [Flex::Hybrid(x, y)] => [x, y].map(|c| { let mut half = cost; half.colored[c] += 1; half }).to_vec(),
        _ => return None,
    };
    let mut yields: Vec<u8> = a.adds.0.iter().enumerate().flat_map(|(i, &n)| std::iter::repeat_n(bit(i), n as usize)).collect();
    let any = if q.color_choices.is_empty() { 0b1_1111 } else { q.color_choices.iter().fold(0, |m, c| m | bit(c as usize)) };
    yields.extend(std::iter::repeat_n(any, usize::from(a.adds_any)));
    if mana_added(a) == 0 {
        let s = q.source.filter(|_| a.mana.is_some())?;
        if let Some(units) = combined_yield(a.text) {
            return Some((costs, units));
        }
        let me = game.state.obj(s).controller;
        let (n, made) = counted_yield(game, me, game.cards.get(game.state.obj(s).card).text)?;
        yields.extend(std::iter::repeat_n(made, n as usize));
    }
    (!yields.is_empty()).then_some((costs, yields))
}

fn is_costed(game: &Game, q: &ActionOption) -> bool {
    mana_ability(game, q).is_some_and(|a| costed_parts(game, q, a).is_some())
}

/// The life each source's ability takes from `me` (a life cost, or damage it deals them), read off a copy of the game
/// that activates it. Asked only where a permanent lists two or more, the only place it can make a difference.
fn pains(game: &Game, me: PlayerId, srcs: &[PaySource], opts: &[Option<&ActionOption>]) -> Vec<u32> {
    let life = game.state.player(me).life;
    let of = |i: usize| {
        let o = opts[i].filter(|o| mana_ability(game, o).is_some())?;
        if srcs.iter().filter(|s| s.source == srcs[i].source).count() < 2 {
            return None;
        }
        let mut copy = game.clone();
        let id = copy.pending()?.id;
        copy.answer(id, me, Answer::Act(mana_action(o, None))).ok()?;
        u32::try_from(life - copy.state.player(me).life).ok()
    };
    (0..srcs.len()).map(|i| of(i).unwrap_or(0)).collect()
}

/// The mana partner B asks for once mode `m` of `request` is taken, on a copy of the game (none when it asks for
/// something else first).
fn mana_asked(game: &Game, me: PlayerId, request: &Request, m: u8) -> u32 {
    let mut copy = game.clone();
    if copy.answer(request.id, me, Answer::Modes(vec![m])).is_err() {
        return u32::MAX;
    }
    match copy.pending().map(|r| &r.kind) {
        Some(RequestKind::PayCosts { remaining, .. }) => remaining.generic + remaining.symbols.iter().sum::<u32>(),
        _ => 0,
    }
}

/// The lower-case verb of the pick that mode `m` of `request` leads to ("sacrifice", "discard"), on a copy of the game.
fn asked_verb(game: &Game, me: PlayerId, request: &Request, m: u8) -> Option<String> {
    let mut copy = game.clone();
    copy.answer(request.id, me, Answer::Modes(vec![m])).ok()?;
    match &copy.pending()?.kind {
        RequestKind::ChooseCards { purpose, .. } => Some(format!("{purpose:?}").to_ascii_lowercase()),
        _ => None,
    }
}

/// Whether partner B's naive payability guess (`looks_payable`) reads play `o` as unpayable for `me`. Partner B lists every
/// play the rules let begin whether or not it can be paid (CR 601.2b-h, 602.2b) and its offers carry no payability marker;
/// gaussian lists only plays whose cost can be paid, so one the guess reads as unpayable is left out and the rest go on to
/// the payment probes below.
pub(crate) fn unpayable(game: &Game, me: PlayerId, o: &ActionOption) -> bool {
    !looks_payable(&Advice::new(game), me, o)
}

/// Whether partner B accepts priority option `o` (`CAST` or `ACTIVATE`, `kicked` for a kicked cast) on a copy of the
/// game without refusing it or rolling back to priority without putting it on the stack (CR 601.2c, 602.2b, 118.3).
fn priority_accepted(game: &Game, me: PlayerId, o: &ActionOption, kicked: bool) -> bool {
    if !game.pending().is_some_and(|r| r.player == me) {
        return true;
    }
    let mut copy = game.clone();
    let is_cast = o.kind == ActionKind::CastSpell;
    let mut act = first_filled(o);
    let mut target_slot = 0usize;
    let mut chosen_targets: Vec<(bool, u32)> = Vec::new();
    fn target_key(t: &Target) -> Option<(bool, u32)> {
        match t {
            Target::Player(q) => Some((true, u32::from(q.0))),
            Target::Object(id) => Some((false, id.0)),
            Target::None | Target::Ability(_) => None,
        }
    }
    if is_cast && o.targets_required > 0 && !o.target_candidates.is_empty() {
        let kept: Vec<Target> = o
            .target_candidates
            .iter()
            .copied()
            .filter(|&t| !matches!(t, Target::Object(id) if o.source == Some(id)))
            .collect();
        let n = if o.targets_optional { 0 } else { o.targets_required as usize };
        if kept.len() < n {
            return false;
        }
        let picked: Vec<Target> = kept.into_iter().take(n).collect();
        chosen_targets.extend(picked.iter().filter_map(target_key));
        target_slot = 1;
        act.targets = picked.into_iter().collect();
    }
    let mut next = Answer::Act(act);
    let mut kick = kicked;
    let is_x = announces_x(game, o);
    for _ in 0..8 {
        let Some(id) = copy.pending().filter(|r| r.player == me).map(|r| r.id) else { return true };
        if copy.answer(id, me, next).is_err() {
            return false;
        }
        let Some(req) = copy.pending() else { return true };
        if matches!(req.kind, RequestKind::Priority { .. }) {
            return copy.state.stack.len() > game.state.stack.len();
        }
        if req.player != me {
            return true;
        }
        next = match &req.kind {
            RequestKind::PayCosts { announcing: true, options, .. } if kick => {
                kick = false;
                match find(options, ActionKind::IncreaseX) {
                    Some(inc) => Answer::Act(Action::of(inc)),
                    None => return false,
                }
            }
            RequestKind::PayCosts { announcing: true, options, least, .. } if !is_x => match find(options, ActionKind::ConfirmCasting) {
                Some(c) => Answer::Act(Action::of(c)),
                None => Answer::Announce(*least),
            },
            RequestKind::ChooseModes { modes, .. } if !modes.is_empty() && modes.iter().all(|m| matches!(m, Label::PayLife(_) | Label::PayGeneric(_))) => return true,
            RequestKind::ChooseModes { additional_cost: true, source, eligible, .. } if mana_or_another_cost(copy.cards.get(copy.state.obj(*source).card).text) => {
                let choices = copy.cards.get(copy.state.obj(*source).card).additional_choice;
                if choices.is_empty() {
                    return !eligible.is_empty();
                }
                let can = payable_choices(&copy, me, *source);
                return eligible.iter().any(|m| can.iter().any(|c| c.0 == *m));
            }
            RequestKind::ChooseModes { additional_cost: true, source, eligible, .. }
                if kick && eligible.len() == 2 && copy.cards.get(copy.state.obj(*source).card).optional_cost.is_some() =>
            {
                kick = false;
                Answer::Modes(vec![eligible[1]])
            }
            RequestKind::ChooseModes { additional_cost: true, source, eligible, .. }
                if copy.cards.get(copy.state.obj(*source).card).modal.is_none() && eligible.contains(&NO_EXTRA_MODE) => Answer::Modes(vec![NO_EXTRA_MODE]),
            RequestKind::ChooseModes { eligible, count, .. } => return eligible.len() >= *count as usize,
            RequestKind::May { purpose: Purpose::PromiseGift(..), .. } => Answer::No,
            RequestKind::ChooseTarget { source, candidates, least, optional, together, .. } if together.is_none() => {
                let exclude_prior = is_cast && target_excludes_earlier(copy.cards.get(copy.state.obj(*source).card).text, target_slot);
                let kept: Vec<Target> = candidates
                    .iter()
                    .copied()
                    .filter(|&t| {
                        let is_self = is_cast && matches!(t, Target::Object(id) if id == *source || o.source == Some(id));
                        let is_prior = exclude_prior && target_key(&t).is_some_and(|k| chosen_targets.contains(&k));
                        !is_self && !is_prior
                    })
                    .collect();
                let n = if *optional { 0 } else { *least as usize };
                if kept.len() < n { return false; }
                let picked: Vec<Target> = kept.into_iter().take(n).collect();
                if is_cast {
                    chosen_targets.extend(picked.iter().filter_map(target_key));
                    target_slot += 1;
                }
                Answer::Targets(picked.into_iter().collect())
            }
            RequestKind::ChooseCards { .. } => {
                let mut chosen: Vec<ObjectId> = Vec::new();
                loop {
                    let Some((cards, v)) = selection_verdict(&copy, req, &chosen) else { return true };
                    if v.complete { break Answer::Cards(chosen); }
                    match cards.iter().enumerate().find(|&(i, c)| v.addable.get(i) && !chosen.contains(c)) {
                        Some((_, &c)) => chosen.push(c),
                        None => return !chosen.is_empty() && chosen.len() < cards.len(),
                    }
                }
            }
            _ => return true,
        };
    }
    true
}

/// Whether `answer` to `request`, asked as a spell is cast, takes the cast back before its payment, on a copy of the
/// game that chooses the first targets: its player has priority again and nothing more is on the stack.
fn takes_back(game: &Game, request: &Request, answer: Answer) -> bool {
    let mut copy = game.clone();
    let mut next = answer;
    for _ in 0..8 {
        let Some(id) = copy.pending().filter(|r| r.player == request.player).map(|r| r.id) else { return false };
        if copy.answer(id, request.player, next).is_err() {
            return false;
        }
        next = match copy.pending().map(|r| &r.kind) {
            Some(RequestKind::Priority { .. }) => return copy.state.stack.len() <= game.state.stack.len(),
            Some(RequestKind::ChooseTarget { candidates, least, together, .. }) if together.is_none() => {
                Answer::Targets(candidates.iter().copied().take((*least).max(1) as usize).collect())
            }
            _ => return false,
        };
    }
    false
}

/// Whether the trigger that asks for its one target with `request` is not put on the stack once it has `t`, on a copy of
/// the game: nothing more is asked for it and the stack has not grown.
fn drops_trigger(game: &Game, request: &Request, t: Target) -> bool {
    let mut copy = game.clone();
    copy.answer(request.id, request.player, Answer::Targets(std::iter::once(t).collect())).is_ok()
        && !matches!(copy.pending().map(|r| &r.kind), Some(RequestKind::ChooseTarget { .. } | RequestKind::ChooseDividedTargets { .. }))
        && copy.state.stack.len() <= game.state.stack.len()
}

/// Whether `source` is a spell or ability on the stack that a player other than `me` controls (CR 113.8, 608.2d).
fn anothers_item(game: &Game, me: PlayerId, source: ObjectId) -> bool {
    game.state.stack.iter().any(|i| i.object == source && i.controller != me)
}

/// Whether "yes" to `request` takes cards out of `me`'s graveyard, on a copy of the game. The spell that asks can reach
/// the graveyard within the same answer (CR 608.2n), so the cards are compared, not their number.
fn yes_empties_graveyard(game: &Game, me: PlayerId, request: &Request) -> bool {
    let mut copy = game.clone();
    let cards = |g: &Game| g.state.zone(Zone::graveyard(me)).iter().copied().collect::<Vec<ObjectId>>();
    copy.answer(request.id, request.player, Answer::Yes).is_err() || any_left(&cards(game), &cards(&copy))
}

/// The land on top of `me`'s library that a "look at the top card of your library. If it's a land card, you may put it
/// onto the battlefield" of `source` would move (CR 701.20a, 608.2d): `None` for another card text, an empty library or a
/// top card that is no land (gaussian poses nothing for it, and the answer stays partner B's ordinary one).
fn looked_land(game: &Game, me: PlayerId, source: ObjectId) -> Option<ObjectId> {
    let top = game.state.library_cards(me).next()?;
    (looks_to_battlefield(game, source) && game.chars(top).types.has(CardType::Land)).then_some(top)
}

/// Whether `source`'s text is "look at the top card of your library. If it's a land card, you may put it onto the
/// battlefield" (CR 701.20a, 608.2d).
fn looks_to_battlefield(game: &Game, source: ObjectId) -> bool {
    let text = game.cards.get(game.state.obj(source).card).text.to_ascii_lowercase();
    text.contains("look at the top card of your library") && text.contains("onto the battlefield")
}

/// The card an "exile the top card ... you may cast it" of `source` exiled (CR 701.13, 601.2): the newest object in either
/// seat's exile zone (an exiled card is a new object, CR 400.7). `None` for another card text or no exiled card.
fn exiled_to_cast(game: &Game, me: PlayerId, source: ObjectId) -> Option<ObjectId> {
    let text = game.cards.get(game.state.obj(source).card).text.to_ascii_lowercase();
    if !text.contains("exile the top card") || !text.contains("you may cast") {
        return None;
    }
    let opp = PlayerId(1 - me.0);
    game.state.zone(Zone::exile(me)).iter().chain(game.state.zone(Zone::exile(opp)).iter()).copied().max()
}

/// Whether `card` is in an exile zone (a permanent or a spell is not: its `may` is about something else).
fn in_exile(game: &Game, card: ObjectId) -> bool {
    game.state.zone(Zone::exile(game.state.obj(card).owner)).contains(&card)
}

/// Whether answering `request` with yes puts a card into `me`'s hand, on a copy of the game.
fn yes_fills_hand(game: &Game, me: PlayerId, request: &Request) -> bool {
    let hand = |g: &Game| g.state.zone(Zone::hand(me)).len();
    let mut copy = game.clone();
    copy.answer(request.id, me, Answer::Yes).is_ok() && hand(&copy) > hand(game)
}

/// Whether cast `o`, whose target's mana value is its `{X}`, has a target with `X` announced as `x` (CR 601.2b, 601.2c):
/// asked of a copy of the game, as partner B lists no target before the announcement.
fn x_has_target(game: &Game, me: PlayerId, o: &ActionOption, x: u32) -> bool {
    let mut copy = game.clone();
    let mut a = Answer::Act(Action::of(o));
    for _ in 0..3 {
        let Some(id) = copy.pending().filter(|r| r.player == me).map(|r| r.id) else { return false };
        if copy.answer(id, me, a).is_err() {
            return false;
        }
        a = match copy.pending().map(|r| &r.kind) {
            Some(RequestKind::PayCosts { announcing: true, .. }) => Answer::Announce(x),
            Some(RequestKind::ChooseTarget { source, candidates, .. }) => {
                return candidates
                    .iter()
                    .any(|&t| o.kind != ActionKind::CastSpell || !matches!(t, Target::Object(id) if id == *source || o.source == Some(id)));
            }
            Some(RequestKind::PayCosts { .. }) => return true,
            _ => return false,
        };
    }
    false
}

/// Whether announcing `x` to the pending `PayCosts { announcing: true }` request stands in partner B
/// (CR 601.2b-c, 602.2b, 107.3): partner B accepts `x`, does not roll the cast or activation back to
/// priority (`base_stack` is the stack length before the play began), and every required `ChooseTarget`
/// and `ChooseCards` (e.g. discarding a card with mana value X or sacrificing X creatures) completes.
fn x_announcement_stands(game: &Game, me: PlayerId, x: u32, base_stack: usize) -> bool {
    let mut copy = game.clone();
    let mut a = Answer::Announce(x);
    for _ in 0..8 {
        let Some(id) = copy.pending().filter(|r| r.player == me).map(|r| r.id) else { return false };
        if copy.answer(id, me, a).is_err() {
            return false;
        }
        let Some(req) = copy.pending() else { return copy.state.stack.len() > base_stack };
        if matches!(req.kind, RequestKind::Priority { .. }) {
            return copy.state.stack.len() > base_stack;
        }
        if req.player != me {
            return true;
        }
        a = match &req.kind {
            RequestKind::PayCosts { announcing: false, .. } => return true,
            RequestKind::ChooseTarget { candidates, least, optional, together, .. } if together.is_none() => {
                let need = if *optional { 0 } else { *least as usize };
                if candidates.len() < need {
                    return false;
                }
                Answer::Targets(candidates.iter().copied().take(need).collect())
            }
            RequestKind::ChooseCards { rule, .. } => {
                let mut chosen: Vec<ObjectId> = Vec::new();
                loop {
                    let Some((cards, v)) = selection_verdict(&copy, req, &chosen) else { return true };
                    if v.complete {
                        break Answer::Cards(chosen);
                    }
                    match cards.iter().enumerate().find(|&(i, c)| v.addable.get(i) && !chosen.contains(c)) {
                        Some((_, &c)) => chosen.push(c),
                        None => return rule.goal.is_some() && !chosen.is_empty(),
                    }
                }
            }
            _ => return true,
        };
    }
    true
}

/// Result of probing which `X` values stand for a priority play (`Canon::payable_x`).
enum XProbe {
    /// Play has no `X` to probe here (no `X`, or another choice precedes the announcement).
    NoX,
    /// Play announces `X`, and no value of `X` stands (must be dropped at priority).
    NoneStand,
    /// Standing values of `X` and whether they were already checked against partner B's announcement request.
    Values(Vec<u32>, bool),
}

/// A payment under way that needs a costed source (`canon_map::costed_plan`).
struct CostedRun {
    /// The whole cost, and the taps still to make.
    cost: ManaCost,
    taps: Vec<ManaTap>,
    /// The plain sources by permanent.
    sources: Vec<(u16, PaySource)>,
    /// The costed sources, and the one whose own cost is being paid.
    costed: Vec<CostedSource>,
    paying: Option<ManaTap>,
    /// No set without a source that sacrifices itself pays.
    sacrificing: bool,
    /// What the payment is for (CR 106.6).
    purpose: PayFor,
}

impl CostedRun {
    /// What the taps still to make, and the one being paid, add.
    fn to_come(&self, paid: Option<&ManaTap>) -> Vec<PaySource> {
        let mut later: Vec<PaySource> = self.sources.iter().filter(|s| s.1.produces & FOR_COSTS == 0 && self.taps.iter().any(|t| !t.costed && t.source == s.0)).map(|s| s.1).collect();
        for t in self.taps.iter().filter(|t| t.costed).chain(paid) {
            let yields = self.costed.iter().find(|k| k.source == t.source).map_or(&[][..], |k| &k.yields);
            for &y in yields {
                // A lone unit is meant for its symbol; of several each has its own.
                let produces = t.sym.map(color_bit).filter(|b| yields.len() == 1 && y & b != 0).unwrap_or(y);
                later.push(PaySource { source: POOL_REF, produces, opt: false, creature: false });
            }
        }
        later
    }
}

/// The sources of `srcs` but those of the permanent of source `i` (the pool's units stay).
fn others_than(srcs: &[PaySource], i: usize) -> Vec<PaySource> {
    let refs = permanents(srcs);
    srcs.iter().zip(&refs).filter(|(_, r)| **r != refs[i] || **r == POOL_REF).map(|(s, _)| *s).collect()
}

/// The units floating in the pool of `me`, by kind.
fn floats(game: &Game, me: PlayerId) -> [u32; 6] {
    let pool = game.state.player(me).pool.0;
    std::array::from_fn(|i| pool[i] as u32)
}

/// What tapping permanent `c` for convoke pays: a colour it has, or generic only (CR 702.51a).
fn tap_pays(game: &Game, c: ObjectId) -> u8 {
    let mut m = 0u8;
    for col in game.chars(c).colors.iter() {
        m |= bit(col as usize);
    }
    if m == 0 { GENERIC_ONLY } else { m }
}

/// Whether spell `s` cast by `me` has `(convoke, improvise, delve)` — either printed on the card or granted by
/// a permanent `me` controls on the battlefield (CR 702.51a, 702.66a, 702.126a, 613.1f).
fn spell_pay_with(game: &Game, me: PlayerId, s: ObjectId) -> (bool, bool, bool) {
    let with = game.cards.get(game.state.obj(s).card).pay_with;
    let (mut convoke, mut improvise, mut delve) = (with.convoke, with.improvise, with.delve);
    let chars = game.chars(s);
    let types = view_type_bits(chars.types);
    let mut colors = 0u8;
    for col in chars.colors.iter() {
        colors |= bit(col as usize);
    }
    for &c in game.state.zone(Zone::BATTLEFIELD) {
        if game.state.obj(c).controller != me {
            continue;
        }
        let (gc, gi, gd) = granted_pay_with(game.cards.get(game.chars(c).card).text, types, colors);
        convoke |= gc;
        improvise |= gi;
        delve |= gd;
    }
    (convoke, improvise, delve)
}

/// Whether `o` activates an ability whose cost includes `{T}` of its own permanent.
fn taps_itself(game: &Game, o: &ActionOption) -> bool {
    o.kind == ActionKind::ActivateAbility
        && o.source.and_then(|s| game.chars(s).abilities().nth(o.index as usize)).is_some_and(|ab| {
            matches!(game.cards.ability(ab), AbilityDef::Activated(a) if a.cost.taps())
        })
}

/// Whether `o` activates an ability whose cost sacrifices its own permanent.
fn sacrifices_itself(game: &Game, o: &ActionOption) -> bool {
    o.kind == ActionKind::ActivateAbility
        && o.source.and_then(|s| game.chars(s).abilities().nth(o.index as usize)).is_some_and(|ab| {
            matches!(game.cards.ability(ab), AbilityDef::Activated(a) if a.cost.sacrifices_self())
        })
}

/// The steps that pay something at a `PayCosts` request, each with its colour where it can make several, and what tells
/// it from the others: two sources with the same text and the same step are one way to pay.
fn steps_on_offer(game: &Game, options: &[ActionOption]) -> Vec<(PayStep, Answer)> {
    let mut out = Vec::new();
    for o in options {
        let (way, makes) = match (o.kind, o.source) {
            (ActionKind::AssignMana, _) => (0, 0),
            (ActionKind::ActivateAbility, _) => match mana_ability(game, o) {
                Some(a) => (1, produces(a)),
                None => continue,
            },
            (ActionKind::TapToPay, Some(s)) => (2, tap_pays(game, s)),
            (ActionKind::ExileToPay, _) => (3, 0),
            _ => continue,
        };
        let text = o.source.map_or("", |s| game.cards.get(game.state.obj(s).card).text);
        let mut colors: Vec<Option<usize>> = o.color_choices.iter().map(|c| Some(c as usize)).collect();
        if colors.is_empty() {
            colors.push(None);
        }
        for c in colors {
            let step = (way, text.as_ptr() as usize, makes, o.index as usize, o.mana.map(|m| m as usize).or(c));
            out.push((step, Answer::Act(mana_action(o, c))));
        }
    }
    out
}

type PayStep = (u8, usize, u8, usize, Option<usize>);

/// Whether partner B's own rules take play `o` to the end of its payment, on copies of the game: the play's other
/// choices are the first legal ones, and the payment steps are tried depth first, at most [`MOST_TRIED`] answers.
/// `true` is a payment found (CR 601.2g, 601.2h). `false` shows nothing: another choice or a longer search may pay.
/// `spent` counts the answers tried in this game.
fn payment_found(game: &Game, p: &Policy, me: PlayerId, o: &ActionOption, kicked: bool, spent: &mut usize) -> bool {
    let Some(first) = game.pending().map(|r| r.id) else { return false };
    let mut fixed = p.clone();
    fixed.paying = o.source;
    let mut start = game.clone();
    if start.answer(first, me, Answer::Act(first_filled(o))).is_err() {
        return false;
    }
    pays(game, &mut fixed, me, vec![(start, kicked)], Some(o), spent) == Some(true)
}

/// Whether the free cast `request` offers ends with the card on the stack, once accepted: `false` where every way to pay its
/// additional costs ("behold a Merfolk or pay {2}") was tried and none pays (CR 118.8, 601.2h).
fn free_cast_pays(game: &Game, p: &Policy, request: &Request, source: ObjectId, spent: &mut usize) -> bool {
    let mut fixed = p.clone();
    fixed.paying = Some(source);
    let mut start = game.clone();
    if start.answer(request.id, request.player, Answer::Yes).is_err() {
        return true;
    }
    pays(game, &mut fixed, request.player, vec![(start, false)], None, spent) != Some(false)
}

/// The search of [`payment_found`] from the copies `open` (`true`: a kick still to announce), for the play `o`, if it is
/// one. `None` where it stopped at its limit.
fn pays(game: &Game, fixed: &mut Policy, me: PlayerId, mut open: Vec<(Game, bool)>, o: Option<&ActionOption>, spent: &mut usize) -> Option<bool> {
    let mut seen = HashSet::new();
    let mut tried = 1;
    // A special action uses no stack (CR 116.1): it was taken once the same play is no longer on offer.
    let ability = |o: &ActionOption| o.source.and_then(|s| game.chars(s).abilities().nth(o.index as usize));
    let special = o.is_some_and(|o| o.kind == ActionKind::ActivateAbility && ability(o).is_some_and(|a| special_ordinal(game, a).is_some()));
    let same = |q: &ActionOption| o.is_some_and(|o| (q.kind, q.source, q.index) == (o.kind, o.source, o.index));
    // A card cast as something resolves takes the place of what resolved.
    let grown = |copy: &Game| copy.state.stack.len() + usize::from(o.is_none()) > game.state.stack.len();
    while let Some((copy, mut kick)) = open.pop() {
        let Some(request) = copy.pending() else { continue };
        let mut next: Vec<Answer> = Vec::new();
        match &request.kind {
            // Nothing was left to pay, or the play was taken back.
            RequestKind::Priority { .. } if grown(&copy) && !kick => return Some(true),
            RequestKind::Priority { options } if special && request.player == me && !options.iter().any(same) => return Some(true),
            RequestKind::Priority { .. } => continue,
            RequestKind::PayCosts { announcing: true, options, .. } if kick => {
                kick = false;
                let Some(o) = find(options, ActionKind::IncreaseX) else { continue };
                next.push(Answer::Act(Action::of(o)));
            }
            RequestKind::PayCosts { announcing: false, remaining, options, .. } if request.player == me => {
                if kick {
                    continue;
                }
                if remaining.is_zero() && find(options, ActionKind::ConfirmCasting).is_some() {
                    return Some(true);
                }
                let mut steps = steps_on_offer(&copy, options);
                let mut all: Vec<PayStep> = steps.iter().map(|s| s.0).collect();
                all.sort_unstable();
                if !seen.insert((total_of(remaining), copy.state.player(me).pool.0.iter().map(|&n| n as usize).collect::<Vec<_>>(), all)) {
                    continue;
                }
                let mut here = HashSet::new();
                steps.retain(|s| here.insert(s.0));
                // The last one is tried first: mana in the pool, then abilities, then what taps or exiles to pay.
                steps.sort_by_key(|s| std::cmp::Reverse(s.0.0));
                next.extend(steps.into_iter().map(|s| s.1));
            }
            RequestKind::ChooseModes { additional_cost: true, eligible, count: 1, .. } if o.is_none() && request.player == me => {
                next.extend(eligible.iter().map(|&m| Answer::Modes(vec![m])));
            }
            _ => next.push(crate::decide(&copy, fixed, request, &mut GameStats::default())),
        }
        let (id, player) = (request.id, request.player);
        for a in next {
            if tried == MOST_TRIED || *spent >= MOST_TRIED_IN_GAME {
                return None;
            }
            tried += 1;
            *spent += 1;
            let mut after = copy.clone();
            if after.answer(id, player, a).is_ok() {
                open.push((after, kick));
            }
        }
    }
    Some(false)
}

/// A cast's mana cost with the cheapest of its additional costs of a choice ("behold a Goblin or pay {2}",
/// "sacrifice a legendary creature or pay {2}"; CR 601.2b, 601.2f, 118.8) whose non-mana parts can be paid.
/// `None` where no choice can be paid.
fn with_choice(game: &Game, me: PlayerId, o: &ActionOption, cost: ManaCost) -> Option<ManaCost> {
    let (ActionKind::CastSpell, Some(s)) = (o.kind, o.source) else { return Some(cost) };
    let choices = game.cards.get(game.state.obj(s).card).additional_choice;
    if choices.is_empty() {
        return Some(cost);
    }
    let summary: Vec<(bool, u32)> = choices.iter().map(|c| (non_mana_cost_payable(game, me, s, &c.cost), total_of(&c.cost.mana))).collect();
    let pick = cheapest_payable_choice(&summary)?;
    Some(cost.plus(&choices[pick].cost.mana))
}

/// Whether `me` can pay every non-mana part of cost `c` for spell `s` (CR 601.2b, 601.2h, 118.3, 119.4):
/// beholding, sacrificing or tapping controlled permanents, paying life, paying energy, or exiling from the graveyard.
fn non_mana_cost_payable(game: &Game, me: PlayerId, s: ObjectId, c: &Cost) -> bool {
    let asker = Asker::spell(s, me);
    let q: &dyn Query = game;
    let mine = |p: &&ObjectId| game.state.obj(**p).controller == me;
    if let Some(part) = c.beholds() {
        let hand = game.state.zone(Zone::hand(me)).iter().filter(|&&h| h != s && part_admits!(q, &asker, &part, h)).count();
        let field = game.state.zone(Zone::BATTLEFIELD).iter().filter(mine).filter(|&&p| part_admits!(q, &asker, &part, p)).count();
        if hand + field < part_count!(&part) as usize {
            return false;
        }
    }
    if let Some(pc) = permanents_part!(c) {
        let sacrificed = pc.rule.does.sacrifices();
        let n = game
            .state
            .zone(Zone::BATTLEFIELD)
            .iter()
            .filter(mine)
            .filter(|&&p| (sacrificed || !game.state.obj(p).tapped) && part_admits!(q, &asker, &pc, p))
            .count();
        if n < part_count!(&pc).max(1) as usize {
            return false;
        }
    }
    if c.life() != 0 && (c.life() as i64) > i64::from(game.state.player(me).life) {
        return false;
    }
    if c.energy() != 0 && (c.energy() as u32) > game.state.player(me).energy() {
        return false;
    }
    if c.parts.exiled_from_graveyard() != 0 {
        let n = game.state.zone(Zone::graveyard(me)).iter().filter(|&&g| g != s).count();
        if n < c.parts.exiled_from_graveyard() as usize {
            return false;
        }
    }
    true
}

/// The additional costs of a choice of spell `s` that can be paid ([`with_choice`]), by their place, with their mana.
fn payable_choices(game: &Game, me: PlayerId, s: ObjectId) -> Vec<(u8, ManaCost)> {
    let choices = game.cards.get(game.state.obj(s).card).additional_choice;
    (0u8..).zip(choices).filter(|(_, c)| non_mana_cost_payable(game, me, s, &c.cost)).map(|(i, c)| (i, c.cost.mana)).collect()
}

/// Whether play `o` may announce an X (CR 107.3a, 601.2b, 602.2b): `{X}` in its mana cost, or an ability's "-X" loyalty
/// cost or cost sized by X ("tap X untapped artifacts", "sacrifice X creatures").
fn announces_x(game: &Game, o: &ActionOption) -> bool {
    if cost_of(game, o).is_some_and(|c| c.x > 0) {
        return true;
    }
    // "As an additional cost, pay X life" (CR 601.2b, 118.3): the X of a cost no mana symbol shows, announced as a mana X is.
    if o.kind == ActionKind::CastSpell && o.source.is_some_and(|s| additional_cost_pays_x(game.cards.get(game.state.obj(s).card).text)) {
        return true;
    }
    let ability = o.source.and_then(|s| game.chars(s).abilities().nth(o.index as usize));
    o.kind == ActionKind::ActivateAbility
        && ability.is_none_or(|a| match game.cards.ability(a) {
            AbilityDef::Activated(d) => {
                // A part whose number is X (partner B's parts; its old variable costs).
                d.cost.loyalty() == Some(LOYALTY_MINUS_X) || d.cost.parts.has_x()
            }
            _ => true,
        })
}

/// The mana cost of the card's one kicker (CR 702.33a), for its kicked cast; `None` for no kicker, a
/// multikicker, a second kicker or a waterbend kicker (no `FLAG_KICKED` form). Another optional cost paid once by a
/// sacrifice (bargain, CR 702.166a; casualty, CR 702.153a) is listed in the same way.
fn kicker_cost(game: &Game, me: PlayerId, o: &ActionOption) -> Option<ManaCost> {
    let s = o.source?;
    let card = game.cards.get(game.state.obj(s).card);
    // A kicker whose cost is not mana alone ("Kicker—Sacrifice an artifact or creature") is the card's one
    // optional kicker cost here.
    let Some(k) = card.kicker.as_ref() else {
        let oc = card.optional_cost.as_ref().filter(|oc| !oc.repeatable && !oc.flash)?;
        return sacrifice_payable(game, me, s, &oc.cost).then_some(oc.cost.mana);
    };
    if k.multi || k.waterbend {
        return None;
    }
    match &k.extra {
        Some(c) if !sacrifice_payable(game, me, s, c) => None,
        _ => Some(k.cost),
    }
}

/// Whether `c`, a kicker's non-mana part, is a sacrifice of permanents the seat can make now: enough permanents
/// it controls pass the cost's filter (CR 702.33a, 118.3), as gaussian lists the kicked cast (`canon_kick.rs`).
/// Any other non-mana part is not followed.
fn sacrifice_payable(game: &Game, me: PlayerId, s: ObjectId, c: &Cost) -> bool {
    permanents_part!(c).is_some_and(|pc| c.parts.iter().count() == 1 && pc.rule.does.sacrifices())
        && non_mana_cost_payable(game, me, s, c)
}

/// A cast's `x`: the engine's way number, except that a printed way cast from a zone other than the hand
/// (flashback from a graveyard) is a cast permitted from another zone, not an alternative cost, and the
/// contract gives it the face, 0 for the front (`canon.rs`, `CAST`).
fn cast_x(game: &Game, o: &ActionOption) -> u16 {
    let printed = (1..WAY_FUSED).contains(&o.index);
    let from_elsewhere = o.source.is_some_and(|s| {
        let ways = &game.cards.get(game.state.obj(s).card).ways;
        ways.get(usize::from(o.index) - 1).is_some_and(|w| w.from != ZoneKind::Hand)
    });
    match o.index {
        // Overload is the card's alternative cost (CR 702.96a); a prototyped spell is cast as another face (CR 718.3).
        // Bestow is the card's first alternative cost too (CR 702.103a, 118.9).
        WAY_OVERLOAD | WAY_BESTOW => 1,
        WAY_PROTOTYPE => PROTOTYPED,
        _ if printed && from_elsewhere => 0,
        way => u16::from(way),
    }
}

/// What a battlefield permanent carries that the `P` record names, as `(damage, +1/+1 counters, -1/-1 counters,
/// loyalty counters, the permanent it is attached to)`; each count saturates at `u16::MAX` as gaussian's does.
/// Proven by replay (#6046): partner B's object holds `damage`, `counters(kind)` and `attached_to`; the counter kinds are
/// `PlusOne`, `MinusOne` and `Loyalty`.
fn perm_marks(game: &Game, o: ObjectId) -> (u16, u16, u16, u16, Option<ObjectId>) {
    let obj = game.state.obj(o);
    let n = |k: CounterKind| obj.counters(k).clamp(0, i32::from(u16::MAX)) as u16;
    (obj.damage.min(u32::from(u16::MAX)) as u16, n(CounterKind::PlusOne), n(CounterKind::MinusOne), n(CounterKind::Loyalty), obj.attached_to)
}

fn canon_step(s: Step) -> u8 {
    match s {
        Step::PrecombatMain => canon::step::PRECOMBAT_MAIN,
        Step::PostcombatMain => canon::step::POSTCOMBAT_MAIN,
        _ => STEP_OTHER,
    }
}

/// The `canon::step` byte of every step, for the `P` record (a decision's `At` folds the steps it never reads).
fn projection_step(s: Step) -> u8 {
    match s {
        Step::Untap => canon::step::UNTAP,
        Step::Upkeep => canon::step::UPKEEP,
        Step::Draw => canon::step::DRAW,
        Step::PrecombatMain => canon::step::PRECOMBAT_MAIN,
        Step::BeginCombat => canon::step::BEGIN_COMBAT,
        Step::DeclareAttackers => canon::step::DECLARE_ATTACKERS,
        Step::DeclareBlockers => canon::step::DECLARE_BLOCKERS,
        Step::CombatDamage => canon::step::COMBAT_DAMAGE,
        Step::EndOfCombat => canon::step::END_COMBAT,
        Step::PostcombatMain => canon::step::POSTCOMBAT_MAIN,
        Step::End => canon::step::END,
        Step::Cleanup => canon::step::CLEANUP,
    }
}

pub(crate) fn at(game: &Game) -> At {
    At {
        turn: game.state.turn.number as u16,
        step: canon_step(game.state.turn.step()),
        active: game.state.turn.active.0,
        // `state.stack` holds abilities as well as spells; the stack zone holds only the spells' cards.
        stack_empty: game.state.stack.is_empty(),
    }
}

/// An option's mana action, the color it makes being the one owed when it can make several.
fn mana_action(o: &ActionOption, want: Option<usize>) -> Action {
    let mut a = first_filled(o);
    if let Some(w) = want
        && let Some(col) = o.color_choices.iter().find(|c| *c as usize == w)
    {
        a.color = Some(col);
    }
    a
}

/// One game's canonical state: the session (policies, `k`, trace) and the refs the deal gave.
pub struct Canon {
    pub sess: Session,
    pub(crate) refs: RefMap<ObjectId>,
    /// The objects in the command zone as of the last [`Self::follow`] (a request's entry): see [`Self::r`].
    command_zone: Vec<ObjectId>,
    /// Objects of the rules' own made in no zone, and how many objects [`Self::follow`] has scanned for them.
    rules_sources: Vec<ObjectId>,
    scanned: usize,
    /// The largest `X` the seat can pay for the cast it has just chosen, for the announcement that follows.
    x_values: Option<Vec<u32>>,
    /// Whether `x_values` was already filtered against partner B's announcement request at priority.
    x_checked: bool,
    /// Stack length right before the current priority play began (for `x_announcement_stands` rollback detection).
    base_stack: usize,
    /// That announcement is how often a multikicker or squad cost is paid.
    counts_kicks: bool,
    /// The source of the unless-pays whose `PAY` was chosen: its re-asks are payment steps, not decisions.
    unless_paying: Option<ObjectId>,
    /// The kicked cast was chosen: the announce that follows kicks it once (`canon::FLAG_KICKED`).
    kick_pending: bool,
    /// The payment counts what one tap adds with the triggers it sets off.
    count_taps: bool,
    /// A land chose to reveal as it enters: which card it shows is no canonical decision (gaussian shows one).
    revealing: Option<ObjectId>,
    /// The `X` announced ahead of the cast's targets (gaussian announces it first, CR 601.2b), for the engine's
    /// announce that comes after them.
    x_announced: Option<u32>,
    /// The `X` last announced for a cast of the object with this ref (CR 107.3m: what it enters with).
    pub(crate) cast_x: HashMap<u16, u32>,
    /// The ref of the permanent whose chosen ability taps it: no tapping source of it while that ability is paid.
    own_tap: Option<u16>,
    /// The ref of the permanent whose chosen ability sacrifices it: none of its self-sacrificing mana abilities pays.
    own_sac: Option<u16>,
    /// Permanents reserved for sacrifice by the chosen ability's own cost (CR 601.2g-h, 602.2b, 701.21a).
    sac_reserve: SacReserve,
    /// For each {2/c} symbol of the chosen cast or activation, whether gaussian pays it with generic mana, then for each
    /// Phyrexian one whether with life: partner B asks which ([`Self::flex_ways`]).
    flex_ways: Vec<bool>,
    /// The single object already chosen in a collapsed optional or unless pick list, waiting for partner B's
    /// follow-up `ChooseCards` request (CR 608.2d, 118.12).
    pub(crate) pending_pick: Option<PendingPick<ObjectId>>,
    /// Follow-up `May` / `ChooseReplacement` answers owed after a `REPLACE` decision with optional effects
    /// (CR 614.1, 616.1, 702.52a).
    pub(crate) pending_replace: Option<PendingReplace<ObjectId>>,
    /// The cards just ordered to go on top of a library, the first put first, for partner B's second request.
    pub(crate) put_top: Vec<ObjectId>,
    /// How many more energy counters the number chosen for "any amount of {E}" pays ([`Self::energy`]).
    pub(crate) energy_owed: Option<u32>,
    /// The order of the sources whose damage a shield prevents, with their damage, that answers its next asks, and the
    /// turn, step, shield source and amount left the next ask has ([`Self::shield_split`]).
    pub(crate) shield_order: Option<((u16, u8, ObjectId, u32), Vec<(ObjectId, u32)>)>,
    /// The source of the mana ability a payment has just activated, and the sources the payment has still to
    /// activate: a cost of that ability partner B asks for next (a card exiled from a graveyard) is no decision.
    taking: Option<(ObjectId, Vec<u16>)>,
    costed_run: Option<CostedRun>,
    /// The run whose taps are all made, for the colours its last source still asks.
    costed_last: Option<CostedRun>,
    /// The symbol the source just activated pays, for the type of mana it may ask.
    wanted: Option<usize>,
    /// What the payment owed when a source of several units was tapped, and the other sources its plan counts on: the
    /// colours of those units (`planned_colors`).
    units_for: Option<(ManaCost, Vec<PaySource>)>,
    /// The answers to the modes and targets of triggers whose order was just chosen (`Canon::order`).
    pub(crate) early: std::collections::VecDeque<Answer>,
    /// The cards each entering object has become so far in its entry (CR 707.5): not offered to it again.
    pub(crate) copied: Vec<(ObjectId, CardId)>,
    /// The cast or activation being made, with its source and the game before it (verbose; [`Play`]).
    play: Option<(Play, ObjectId, Box<Game>)>,
    /// The payment being answered (verbose; [`PaymentNote`]), and the decision count and number of the `M` records written last.
    payment: Option<PaymentNote>,
    payments: (u32, u16),
    /// How many times the X of the payment in progress is still to be raised (`Canon::payment_x`).
    raise_x: u32,
    /// The spell or ability whose payment needs a source that sacrifices itself (grain rule 2).
    sacrificing: Option<ObjectId>,
    /// The payment in progress uses a source both ways, tapped and then sacrificed: no set of one way each paid when it was
    /// planned (`canon_map::best_units_once`).
    both_ways: bool,
    /// The sources (by ref) activated so far for the payment in progress, and what it pays for.
    used: Vec<u16>,
    used_for: Option<ObjectId>,
    /// The mana with a restriction made in the mana phase of the payment in progress: no part of partner B's pool row nor
    /// taken off what is owed until the tap phase ([`PayPhase`]).
    held: Vec<u8>,
    /// The answer to the second ask of an unless payment with two ways, chosen at the first.
    second_way: Option<(ObjectId, bool)>,
    /// The payment of the cast or activation being made has begun: its targets are chosen (CR 601.2c, 601.2g).
    payment_begun: bool,
    /// Earlier targets (by canonical ref) chosen for the spell cast in progress: `(purpose, instances_seen, refs)`.
    /// Cleared when a different cast starts, payment begins, or priority returns (CR 115.3, 601.2c).
    cast_targets: Option<(u64, usize, Vec<u16>)>,
    /// The sets of modes the cast just chosen can pay for ([`Self::payable_modes`]).
    pub(crate) mode_sets: Option<Vec<u32>>,
    /// The answers [`payment_found`] has tried in this game.
    tried: usize,
    /// What [`Self::read_yield`] read since the last priority decision.
    yields: HashMap<(ObjectId, usize), Option<Vec<u8>>>,
}

impl Canon {
    pub fn new(game: &Game, deal: &Deal, policy: PolicyName, verbose: bool) -> Canon {
        let mut refs = RefMap::default();
        for seat in 0..deal.seats.len() {
            let s = PlayerId(seat as u8);
            let hand: Vec<ObjectId> = game.state.zone(Zone::hand(s)).to_vec();
            let lib: Vec<ObjectId> = game.state.library_cards(s).collect();
            for (i, id) in hand.into_iter().chain(lib).enumerate() {
                refs.deal(id, deal.ref_of(seat, i));
            }
        }
        let mut sess = Session::new(policy, deal.game, deal.seed, deal.seats.len() as u8, verbose);
        sess.trace_chars = std::env::var_os("XENGINE_TRACE_CHARS").is_some_and(|v| v == "1");
        Canon { sess, refs, command_zone: Vec::new(), rules_sources: Vec::new(), scanned: 0, used: Vec::new(), used_for: None, held: Vec::new(), second_way: None, play: None, payment: None, payments: (0, 0), x_values: None, x_checked: false, base_stack: 0, counts_kicks: false, unless_paying: None, kick_pending: false, count_taps: false, revealing: None, own_tap: None, own_sac: None, sac_reserve: SacReserve::default(), x_announced: None, cast_x: HashMap::new(), flex_ways: Vec::new(), pending_pick: None, pending_replace: None, put_top: Vec::new(), energy_owed: None, shield_order: None, taking: None, costed_run: None, costed_last: None, wanted: None, units_for: None, early: std::collections::VecDeque::new(), sacrificing: None, both_ways: false, payment_begun: false, cast_targets: None, mode_sets: None, tried: 0, yields: HashMap::new(), copied: Vec::new(), raise_x: 0 }
    }

    /// A link to an object the engine has since taken back (an object made only to be asked about is popped
    /// again) is not followed: the lookup is checked, never indexed.
    pub(crate) fn follow(&mut self, game: &Game) {
        let objects = &game.state.objects;
        self.refs.follow(|id| objects.get(id.index()).and_then(|o| o.became).filter(|n| objects.get(n.index()).is_some()));
        self.command_zone.clear();
        self.command_zone.extend(game.state.zone(Zone::COMMAND).iter().copied());
        // The rules' own source of the monarch's or a dungeon room's ability is an object made in no zone (`Zone::GONE`),
        // never on the battlefield or the stack: it takes no ref either.
        for i in self.scanned..game.state.objects.len() {
            let id = ObjectId(i as _);
            if game.state.objects[i].zone.is(ZoneKind::Gone) && self.refs.get(id).is_none() {
                self.rules_sources.push(id);
            }
        }
        self.scanned = game.state.objects.len();
        self.command_zone.extend(self.rules_sources.iter().copied());
    }

    /// Each seat's library by ref, top first: what [`Self::observe_shuffles`] compares an answer's shuffles with.
    pub(crate) fn libraries(&mut self, game: &Game) -> Vec<Vec<u16>> {
        self.follow(game);
        (0..game.state.players.len()).map(|s| self.library_refs(game, s as u8)).collect()
    }

    /// Each seat's hand by ref: what [`Self::observe_discards`] compares an answer's discards with.
    pub(crate) fn hands(&mut self, game: &Game) -> Vec<Vec<u16>> {
        self.follow(game);
        (0..game.state.players.len()).map(|s| self.zone_refs(game, Zone::hand(PlayerId(s as u8)))).collect()
    }

    fn zone_refs(&self, game: &Game, zone: Zone) -> Vec<u16> {
        game.state.zone(zone).iter().map(|&o| self.refs.get(o).unwrap_or(REF_NONE)).collect()
    }

    /// Writes an `R … c` line for the cards the answer moved from a seat's hand to its graveyard, the first put there
    /// first, then those moved to exile: a card with madness is discarded there (CR 702.35a). Partner B does not say
    /// whether a card was picked at random; gaussian reads the line only where its own is.
    pub(crate) fn observe_discards(&mut self, game: &Game, before: &[Vec<u16>]) {
        self.follow(game);
        for (seat, old) in (0u8..).zip(before) {
            let yard = self.zone_refs(game, Zone::graveyard(PlayerId(seat)));
            let exile = self.zone_refs(game, Zone::exile(PlayerId(seat)));
            if let Some(line) = observed_discard(self.sess.game, self.sess.k, seat, old, (&yard, &exile)) {
                self.sess.side(&line);
            }
        }
    }

    fn library_refs(&self, game: &Game, seat: u8) -> Vec<u16> {
        game.state.library_cards(PlayerId(seat)).map(|o| self.refs.get(o).unwrap_or(REF_NONE)).collect()
    }

    /// Writes an `R` line for each library shuffle the answer made (`Event::Shuffled` in `log[from..]`), for
    /// gaussian to follow (#3733; the engine rebuilds its library from its own history, so it is the one whose
    /// order is shared), then names the cards as gaussian does: the card now at each position takes the ref of
    /// the card that stood there (`canon_chance.rs`). `before` is [`Self::libraries`] before the answer. A
    /// second shuffle of a library in the same answer is written as keeping the order the first line gave.
    pub(crate) fn observe_shuffles(&mut self, game: &Game, from: usize, before: &[Vec<u16>]) {
        let seats: Vec<u8> = game
            .log
            .get(from..)
            .unwrap_or_default()
            .iter()
            .filter_map(|r| match &r.event {
                Event::Shuffled { player, .. } => Some(player.0),
                _ => None,
            })
            .collect();
        // First: a card put back from exile (CR 400.7) is a new object, and its ref is the card's.
        self.follow(game);
        self.observe_bottoms(game, before, &seats);
        if seats.is_empty() {
            return;
        }
        let mut done: Vec<u8> = Vec::new();
        for seat in seats {
            let ids: Vec<ObjectId> = game.state.library_cards(PlayerId(seat)).collect();
            let after = self.library_refs(game, seat);
            let old = if done.contains(&seat) { &after } else { before.get(usize::from(seat)).unwrap_or(&after) };
            match (observed_shuffle(self.sess.game, self.sess.k, seat, old, &after), shuffled_cards(old, &after)) {
                (Some(line), Some(named)) => {
                    self.sess.side(&line);
                    self.refs.relabel(&ids, &named);
                }
                _ => self.sess.exception(ExceptionClass::Chance, "shuffle of a library holding a card with no ref"),
            }
            done.push(seat);
        }
    }

    /// Writes an `R … f` line for each coin flip the answer made (`Event::CoinFlipped` in `log[from..]`; CR 705.1,
    /// 705.2), in the order they occurred, for gaussian to follow (`--shuffles`).
    pub(crate) fn observe_flips(&mut self, game: &Game, from: usize) {
        let flips: Vec<(u8, bool)> = game
            .log
            .get(from..)
            .unwrap_or_default()
            .iter()
            .filter_map(|r| match &r.event {
                Event::CoinFlipped { player, result, .. } => Some((player.0, result.won() || result.heads())),
                _ => None,
            })
            .collect();
        for (seat, won_or_heads) in flips {
            let line = observed_flip(self.sess.game, self.sess.k, seat, won_or_heads);
            self.sess.side(&line);
        }
    }

    /// Writes an `R … b` line for each library, but the shuffled ones, whose bottom the answer put two or more cards on
    /// (CR 401.4). Partner B does not say whether their order was random; gaussian reads the line only where its own is.
    fn observe_bottoms(&mut self, game: &Game, before: &[Vec<u16>], shuffled: &[u8]) {
        for (seat, old) in (0u8..).zip(before).filter(|(s, _)| !shuffled.contains(s)) {
            let after = self.library_refs(game, seat);
            if after == *old {
                continue;
            }
            let (part, whole) = (observed_bottom(self.sess.game, self.sess.k, seat, old, &after), observed_whole(self.sess.game, self.sess.k, seat, &after));
            for line in whole.iter().chain(part.iter().filter(|p| whole.as_ref() != Some(*p))) {
                self.sess.side(line);
            }
        }
    }

    /// Gives each permanent made during play that has no ref yet the next created ref, in the order the engine
    /// made them (object ids rise), those of one event kind by kind ([`creation_order`]), before a request names any: a
    /// token that is not shown at once still takes its place in creation order (`0x4000 + n`, as gaussian counts).
    fn mint_created(&mut self, game: &Game) {
        self.follow(game);
        // A copy of a spell is made on the stack (CR 707.10), and is one too.
        let copies = game.state.zone(Zone::STACK).iter().filter(|&&o| game.state.obj(o).card_copy);
        let made = game.state.zone(Zone::BATTLEFIELD).iter().chain(copies);
        let mut fresh: Vec<ObjectId> = made.copied().filter(|&o| self.refs.get(o).is_none()).collect();
        fresh.sort_by_key(|o| o.0);
        let kinds: Vec<(u32, String)> =
            fresh.iter().map(|&o| (o.0, game.cards.get(game.state.obj(o).card).name.to_string())).collect();
        for i in creation_order(&kinds) {
            self.refs.get_or_create(fresh[i], 0);
        }
    }

    /// The `C` record of a sync point (`Session::chars`, #5174): each battlefield permanent's characteristics after
    /// partner B's own layers, power and toughness after layer 7 (CR 613.4), card types and colours (CR 613.1d,
    /// 613.1e). Names never enter it. Read only, as gaussian reads its `chars` pull; nothing when the flag is off.
    pub(crate) fn sync_chars(&mut self, game: &Game) {
        if !self.sess.trace_chars {
            return;
        }
        let mut rows: Vec<crate::trace::PermChars> = Vec::new();
        for &o in game.state.zone(Zone::BATTLEFIELD).iter() {
            let c = game.chars(o);
            rows.push(perm_chars(self.refs.get(o).unwrap_or(REF_NONE), view_type_bits(c.types), c.colors.0, c.power, c.toughness));
        }
        self.sess.chars(&mut rows);
    }

    /// The sync points' side records: the `P` projection (verbose) and the `C` characteristics (`XENGINE_TRACE_CHARS`),
    /// in gaussian's order (`P` after the `S` it has and this driver has not, then `C`). `priority` is the seat the
    /// decision is posed to; at the game's start the active seat holds it.
    pub(crate) fn sync_state(&mut self, game: &Game, priority: u8) {
        self.sync_projection(game, priority);
        self.sync_pools(game);
        self.sync_zones(game);
        self.sync_chars(game);
    }

    /// The verbose `Y` record of a sync point (#6039): each seat's floating mana, `WUBRGC` as six hex digits (a count
    /// over 15 reads 15, as gaussian's `push_counts` clamps), seats joined by tabs. Partner B's pool row holds
    /// unrestricted mana only (the restricted group `,r…` gaussian may add is not in it), so a seat holding restricted
    /// mana reads as a difference of that group. Side data and no `S`.
    pub(crate) fn sync_pools(&mut self, game: &Game) {
        if !self.sess.verbose {
            return;
        }
        let n = game.state.players.len().min(canon::MAX_SEATS);
        let fields: Vec<String> = (0..n)
            .map(|s| floats(game, PlayerId(s as u8)).iter().map(|&c| format!("{:x}", c.min(0xf))).collect())
            .collect();
        self.sess.pools(&fields.join("\t"));
    }

    /// The verbose `L` record of a sync point (#6122): each seat's `hand;library` refs in this driver's refs, the hand
    /// ascending and the library top first, as gaussian's `emit_zones` writes them. A card with no ref yet is left out,
    /// as gaussian's `ref_of` leaves one out. Side data and no `S`.
    pub(crate) fn sync_zones(&mut self, game: &Game) {
        if !self.sess.verbose {
            return;
        }
        let n = game.state.players.len().min(canon::MAX_SEATS);
        let list = |ids: &[ObjectId], sort: bool| -> String {
            let mut refs: Vec<u16> = ids.iter().filter_map(|&o| self.refs.get(o)).collect();
            if sort {
                refs.sort_unstable();
            }
            refs.iter().map(|r| format!("{r:x}")).collect::<Vec<_>>().join(",")
        };
        let fields: Vec<String> = (0..n)
            .map(|s| {
                let me = PlayerId(s as u8);
                let lib: Vec<ObjectId> = game.state.library_cards(me).collect();
                format!("{};{}", list(game.state.zone(Zone::hand(me)), true), list(&lib, false))
            })
            .collect();
        self.sess.zones(&fields.join("\t"));
    }

    /// The verbose `P` record of a sync point (#6039): partner B's board in `canon.rs`'s `Projection` layout with this
    /// driver's refs, as gaussian's `canon_state.rs` captures it. Side data and no `S` (an `S` enters the rolling
    /// digest and the comparison). An object with no ref yet is left out, as gaussian's `ref_of` leaves one out.
    /// Proven by replay (#6046): on matched games these rows equal gaussian's at every shared `k`.
    pub(crate) fn sync_projection(&mut self, game: &Game, priority: u8) {
        if !self.sess.verbose {
            return;
        }
        self.follow(game);
        let n = game.state.players.len().min(canon::MAX_SEATS);
        let zeros = [0u16; canon::MAX_SEATS];
        let seats: Vec<canon::SeatProjection> = (0..n)
            .map(|s| {
                let me = PlayerId(s as u8);
                let pl = game.state.player(me);
                canon::SeatProjection {
                    life: pl.life,
                    lost: u8::from(self.sess.live & (1 << s) == 0),
                    poison: pl.poison().min(u32::from(u8::MAX)) as u8,
                    hand_count: game.state.zone(Zone::hand(me)).len() as u16,
                    library_count: game.state.library_cards(me).count() as u16,
                    commander_tax: 0,
                    commander_damage: &zeros[..n],
                }
            })
            .collect();
        let refs = &self.refs;
        // A card (not a copy) by ref, ascending; a token or copy has none of the lists' entries (gaussian's `kept`).
        let listed = |ids: &[ObjectId]| -> Vec<u16> {
            let mut out: Vec<u16> = ids.iter().filter(|&&o| !game.state.obj(o).card_copy).filter_map(|&o| refs.get(o)).collect();
            out.sort_unstable();
            out
        };
        let mut graveyard: Vec<u16> = Vec::new();
        for s in 0..n {
            graveyard.extend(listed(game.state.zone(Zone::graveyard(PlayerId(s as u8)))));
        }
        graveyard.sort_unstable();
        let mut exile: Vec<u16> = Vec::new();
        for s in 0..n {
            exile.extend(listed(game.state.zone(Zone::exile(PlayerId(s as u8)))));
        }
        exile.sort_unstable();
        let mut battlefield: Vec<canon::BattlefieldEntry> = Vec::new();
        for &o in game.state.zone(Zone::BATTLEFIELD) {
            let Some(obj_ref) = refs.get(o) else { continue };
            let obj = game.state.obj(o);
            let (damage, plus_one, minus_one, loyalty, host) = perm_marks(game, o);
            let attached_to = host.and_then(|h| refs.get(h)).unwrap_or(REF_NONE);
            battlefield.push(canon::BattlefieldEntry { obj_ref, controller: obj.controller.0, tapped: u8::from(obj.tapped), damage, plus_one, minus_one, loyalty, attached_to });
        }
        battlefield.sort_unstable_by_key(|e| e.obj_ref);
        // The stack zone holds the spells' cards, bottom first here; the projection lists the top first.
        let mut stack: Vec<u16> = game.state.zone(Zone::STACK).iter().filter_map(|&o| refs.get(o)).collect();
        stack.reverse();
        // The projection carries the full step (`canon::step`), not the decision's coarse `At` step; before the first turn
        // (the game's start sync) it reads as gaussian's first sync, turn 1 at upkeep.
        let (turn, step) = match game.state.turn.number {
            0 => (1, canon::step::UPKEEP),
            t => (t as u16, projection_step(game.state.turn.step())),
        };
        let proj = canon::Projection {
            turn,
            step,
            active: game.state.turn.active.0,
            priority,
            seats: &seats,
            graveyard: &graveyard,
            exile: &exile,
            command: &[],
            battlefield: &battlefield,
            stack: &stack,
        };
        self.sess.projection(&proj);
    }

    /// ASSUMPTION A6: an object made during play off the battlefield gets its ref the first time a request shows
    /// it; one on the battlefield gets it by [`Self::mint_created`].
    ///
    /// An object in the command zone that holds no ref yet (the monarch's marker, a dungeon, an emblem: not a commander,
    /// which is dealt one) takes none and is `REF_NONE`, as gaussian's `canon.rs` contract says (#6016): it must not
    /// shift the created refs of the objects made after it.
    pub(crate) fn r(&mut self, id: Option<ObjectId>) -> u16 {
        id.map_or(REF_NONE, |i| match self.refs.get(i) {
            Some(r) => r,
            None if self.command_zone.contains(&i) => REF_NONE,
            None => self.refs.get_or_create(i, 0),
        })
    }

    /// The units mana option `o` adds where its definition states no constant ("add {G}{G} instead", "for each"), or where
    /// the colour it may add is none (a commander's identity with no commander, CR 903.4): probed at the priority decision
    /// and kept for the payment that follows it, else the one amount its text prints. `None` when neither says.
    fn read_yield(&mut self, game: &Game, me: PlayerId, o: &ActionOption, text: &str) -> Option<Vec<u8>> {
        let key = (o.source?, o.index as usize);
        if let Some(known) = self.yields.get(&key) {
            return known.clone();
        }
        // A copy that still waits for the permanents the cost takes has made nothing yet: the text says what it will make.
        let waits = |units: &Vec<u8>| units.is_empty() && mana_ability(game, o).is_some_and(|a| permanents_part!(&a.cost).is_some());
        let read = probed_yield(game, me, o).filter(|u| !waits(u)).or_else(|| printed_yield(text));
        self.yields.insert(key, read.clone());
        read
    }

    fn pool_and_sources<'a>(&mut self, game: &Game, me: PlayerId, options: &'a [ActionOption]) -> (Vec<PaySource>, Vec<Option<&'a ActionOption>>) {
        self.pool_and_sources_for(game, me, options, None)
    }

    fn pool_and_sources_for<'a>(&mut self, game: &Game, me: PlayerId, options: &'a [ActionOption], paying_obj: Option<ObjectId>) -> (Vec<PaySource>, Vec<Option<&'a ActionOption>>) {
        let mut srcs = Vec::new();
        let mut opts = Vec::new();
        let mut extra = 0u16;
        // Floating mana is spent through the engine's `AssignMana` option for its kind: each unit in the pool is
        // one source that answers with that option, and an option is not counted again as a source of its own.
        // While a payment is in progress, a unit the engine offers no option for cannot pay there, so it is no
        // source. At a priority decision no payment is in progress and no `AssignMana` option is on offer: each
        // floating unit counts as a source then (CR 106.4, 601.2g), and a bare entry answers nothing (`pay` is
        // never asked at priority).
        let paying = options.iter().any(|o| matches!(o.kind, ActionKind::AssignMana | ActionKind::ConfirmCasting | ActionKind::CancelCasting));
        let pool = game.state.player(me).pool.0;
        let assign = |i: usize| options.iter().find(|o| o.kind == ActionKind::AssignMana && o.mana.is_some_and(|m| m as usize == i));
        for (i, n) in pool.iter().enumerate() {
            let o = assign(i);
            if o.is_none() && paying {
                continue;
            }
            // The row leaves out mana with a restriction (CR 106.6). Of a colour it shows, a second option is such mana.
            let kinds = options.iter().filter(|o| o.kind == ActionKind::AssignMana && o.mana.is_some_and(|m| m as usize == i)).count();
            for _ in 0..pool_units(u32::from(*n), kinds, || o.map_or(0, |o| uses_on_a_copy(game, me, o, None))) {
                srcs.push(PaySource { source: POOL_REF, produces: bit(i), opt: o.is_some(), creature: false });
                opts.push(o);
            }
        }
        // A permanent may add mana of its own each time another is tapped for some (CR 605.4a): what a tap adds is read
        // off a copy then. A payment counts on it only where nothing else pays (`canon.rs`, grain rule 2): else it plans
        // again after a tap that made more.
        let more = (!paying || self.count_taps) && more_for_a_tap(game, me);
        for o in options {
            match o.kind {
                ActionKind::AssignMana => {
                    if let Some(m) = o.mana
                        && pool.get(m as usize).is_none_or(|&n| n == 0)
                        && assign(m as usize).is_some_and(|first| std::ptr::eq(first, o))
                    {
                        // An option for mana the pool row does not show (restricted mana): as many units as it can be
                        // taken for, one after another.
                        for _ in 0..uses_on_a_copy(game, me, o, None) {
                            srcs.push(PaySource { source: POOL_REF, produces: bit(m as usize), opt: true, creature: false });
                            opts.push(Some(o));
                        }
                    }
                }
                ActionKind::ActivateAbility => {
                    // A mana ability that costs as much mana as it adds (CR 605.1a: "{1}: add one mana of any
                    // colour") adds nothing to what can be paid, so it is no source.
                    if let Some(a) = mana_ability(game, o).filter(|a| adds_more_than_it_costs(a) && !o.source.is_some_and(|s| summoning_sick_tap(game, s, a))) {
                        let source = self.r(o.source);
                        // A source whose colour was chosen as it entered (CR 105.4) offers only that colour:
                        // the option lists the colours a tap can make.
                        let mut made = produces(a);
                        let card_text = o.source.map_or("", |s| game.cards.get(game.state.obj(s).card).text);
                        if more && a.cost.sacrifices_self() && mana_spent(a) == 0 && let Some(units) = o.source.and_then(|s| sacrificed_yield(game, me, s)) {
                            let creature = o.source.is_some_and(|s| is_creature(game, s));
                            for (i, produces) in units.into_iter().enumerate() {
                                extra += u16::from(i > 0);
                                srcs.push(PaySource { source: if i > 0 { EXTRA_REF + extra } else { source }, produces, opt: true, creature });
                                opts.push(Some(o));
                            }
                            continue;
                        }
                        let key = o.source.map(|s| (s, o.index as usize + TAPPED_FOR_MORE)).filter(|_| more && a.cost.taps() && mana_spent(a) == 0);
                        let tapped = key.and_then(|k| self.yields.entry(k).or_insert_with(|| probed_yield(game, me, o)).clone());
                        if let Some(units) = tapped.filter(|u| u.len() as u32 > mana_added(a)) {
                            let creature = o.source.is_some_and(|s| is_creature(game, s));
                            for (i, produces) in units.into_iter().enumerate() {
                                extra += u16::from(i > 0);
                                srcs.push(PaySource { source: if i > 0 { EXTRA_REF + extra } else { source }, produces, opt: true, creature });
                                opts.push(Some(o));
                            }
                            continue;
                        }
                        let unstated = (made == 0 && a.mana.is_some()) || (a.adds_any > 0 && o.color_choices.is_empty());
                        if unstated && let Some(mut units) = self.read_yield(game, me, o, card_text) {
                            // One activation's units, as often as the permanents it taps or sacrifices allow.
                            let times = o.source.map_or(1, |s| activations(game, me, a, s, None)) as usize;
                            units = units.repeat(times);
                            let creature = o.source.is_some_and(|s| is_creature(game, s));
                            for (i, produces) in units.into_iter().enumerate() {
                                extra += u16::from(i > 0);
                                srcs.push(PaySource { source: if i > 0 { EXTRA_REF + extra } else { source }, produces, opt: true, creature });
                                opts.push(Some(o));
                            }
                            continue;
                        }
                        // A tap that adds mana of two or more kinds makes one unit of each, and not
                        // two of either (CR 605.3a).
                        if let Some(units) = mixed_units(game, me, o.source, a) {
                            let creature = o.source.is_some_and(|s| is_creature(game, s));
                            for (i, produces) in units.into_iter().enumerate() {
                                extra += u16::from(i > 0);
                                srcs.push(PaySource { source: if i > 0 { EXTRA_REF + extra } else { source }, produces, opt: true, creature });
                                opts.push(Some(o));
                            }
                            continue;
                        }
                        let counted = if made == 0 && a.mana.is_some() { counted_yield(game, me, card_text) } else { None };
                        if counted.is_some_and(|(n, _)| n == 0) {
                            continue;
                        }
                        if let Some((_, m)) = counted {
                            made = m;
                        }
                        // A yield the definition does not state as a constant (more under a condition) is at
                        // least one mana, colourless standing in for it; a counted one ("for each") may be none.
                        if made == 0
                            && o.source.is_some_and(|s| !game.cards.get(game.state.obj(s).card).text.contains("for each"))
                        {
                            made = COLORLESS;
                        }
                        if a.adds_any > 0 && !o.color_choices.is_empty() {
                            made &= !0b1_1111;
                            for c in o.color_choices.iter() {
                                made |= bit(c as usize);
                            }
                        }
                        let creature = o.source.is_some_and(|s| is_creature(game, s));
                        // "Sacrifice this: add {B}" beside a {T} ability of the same permanent (CR 605.1a, 601.2g): it can
                        // be tapped and then sacrificed, so this unit is one more of that permanent's.
                        let after_tap = a.cost.sacrifices_self() && !a.cost.taps() && permanents(&srcs).last() == Some(&source) && opts.last().is_some_and(|q| q.is_some_and(|q| taps_only(game, q)));
                        extra += u16::from(after_tap);
                        srcs.push(PaySource { source: if after_tap { EXTRA_REF + extra } else { source }, produces: made, opt: true, creature });
                        opts.push(Some(o));
                        // A tap that adds two or more (a land sacrificed for two, CR 605.3a) is one unit per
                        // mana: the units past the first take refs of their own, after every permanent's.
                        // One without {T} that is paid with counters of its own source is activated as long as they last.
                        let again = if !a.cost.taps() && !a.cost.sacrifices_self() && mana_spent(a) == 0 && permanents_part!(&a.cost).is_none() && pays_with_counters(card_text) {
                            uses_on_a_copy(game, me, o, o.color_choices.iter().next().map(|c| c as usize))
                        } else {
                            1
                        };
                        let units = counted.map_or(multi_units(game, me, o.source, a), |(n, _)| n) * again;
                        for _ in 1..units.max(1) {
                            extra += 1;
                            srcs.push(PaySource { source: EXTRA_REF + extra, produces: made, opt: true, creature });
                            opts.push(Some(o));
                        }
                    }
                }
                _ => {}
            }
        }
        // Second pass for convoke/improvise/delve so a permanent with both a mana ability (e.g. a multi-mana
        // artifact) and `TapToPay` always lists its mana ability first.
        let convoke = paying_obj
            .filter(|&s| game.state.objects.get(s.index()).is_some())
            .map_or(true, |s| spell_pay_with(game, me, s).0);
        for o in options {
            match o.kind {
                // A creature tapped for convoke (its colours or generic) or an artifact for improvise (generic only; CR 702.51a, 702.126a).
                ActionKind::TapToPay => {
                    if let Some(c) = o.source {
                        let source = self.r(Some(c));
                        let creature = is_creature(game, c);
                        let made = if convoke && creature { tap_pays(game, c) } else { GENERIC_ONLY };
                        srcs.push(PaySource { source, produces: made, opt: true, creature });
                        opts.push(Some(o));
                    }
                }
                // A card exiled from the graveyard for delve pays generic {1} only (CR 702.66a).
                ActionKind::ExileToPay => {
                    if let Some(c) = o.source {
                        let source = self.r(Some(c));
                        srcs.push(PaySource { source, produces: GENERIC_ONLY, opt: true, creature: false });
                        opts.push(Some(o));
                    }
                }
                _ => {}
            }
        }
        (srcs, opts)
    }

    /// The untapped creatures (convoke) or artifacts (improvise) the seat could tap for cast `o`, as sources
    /// for the affordability test (no option names them before the cast begins).
    fn tap_sources(&mut self, game: &Game, me: PlayerId, o: &ActionOption) -> Vec<PaySource> {
        let Some(s) = o.source.filter(|_| o.kind == ActionKind::CastSpell) else { return Vec::new() };
        let (convoke, improvise, delve) = spell_pay_with(game, me, s);
        let mut out = Vec::new();
        for &c in game.state.zone(Zone::BATTLEFIELD) {
            let obj = game.state.obj(c);
            if obj.controller != me || obj.tapped {
                continue;
            }
            let types = game.chars(c).types;
            if convoke && types.has(CardType::Creature) {
                let source = self.r(Some(c));
                out.push(PaySource { source, produces: tap_pays(game, c), opt: false, creature: true });
            } else if improvise && types.has(CardType::Artifact) {
                let source = self.r(Some(c));
                out.push(PaySource { source, produces: GENERIC_ONLY, opt: false, creature: types.has(CardType::Creature) });
            }
        }
        // Delve (CR 702.66a): each card exiled from the graveyard pays generic {1} only.
        if delve {
            for &c in game.state.zone(Zone::graveyard(me)) {
                if c != s {
                    let source = self.r(Some(c));
                    out.push(PaySource { source, produces: GENERIC_ONLY, opt: false, creature: false });
                }
            }
        }
        out
    }

    /// Per-source `(taps, sacs)` metadata parallel to `srcs` and `opts`, for enforcing grain rule 2
    /// ("a permanent is tapped or sacrificed at most once"; CR 118.3, 601.2g-h, 602.2b, 701.21a).
    fn resource_costs(&mut self, game: &Game, me: PlayerId, srcs: &[PaySource], opts: &[Option<&ActionOption>], own_tap: Option<u16>) -> (Vec<TapCost>, Vec<TapCost>) {
        let perms = permanents(srcs);
        let keys: Vec<(u16, Option<usize>)> = srcs
            .iter()
            .zip(opts)
            .enumerate()
            .map(|(i, (s, o))| {
                let perm = if s.source == POOL_REF { POOL_REF } else { perms[i] };
                let ab = o.filter(|o| o.kind == ActionKind::ActivateAbility).map(|o| o.index as usize);
                (perm, ab)
            })
            .collect();
        let mut group_ids: Vec<(u16, Option<usize>)> = Vec::new();
        let mut taps = Vec::with_capacity(srcs.len());
        let mut sacs = Vec::with_capacity(srcs.len());
        for ((s, &o), &key) in srcs.iter().zip(opts).zip(&keys) {
            let perm = key.0;
            if perm == POOL_REF {
                taps.push(TapCost::default());
                sacs.push(TapCost::default());
                continue;
            }
            let group = group_ids.iter().position(|&k| k == key).unwrap_or_else(|| {
                group_ids.push(key);
                group_ids.len() - 1
            });
            let ability = o.and_then(|o| mana_ability(game, o));
            let taps_self = source_taps_self(game, s, o);
            let sacs_self = ability.is_some_and(|a| a.cost.sacrifices_self());
            let total = keys.iter().filter(|&&k| k == key).count();
            let tap_others = ability.zip(o.and_then(|o| o.source)).and_then(|(a, q)| {
                let pc = permanents_part!(&a.cost).filter(|_| !sacrifices_another(game, q, a))?;
                let mut refs: Vec<u16> = payers(game, me, a, q, None).into_iter().map(|p| self.r(Some(p))).collect();
                let count = (part_count!(&pc) as usize).max(1);
                let acts = if a.cost.taps() { 1 } else { (refs.len() / count).max(1) };
                let each = (total / acts).max(1);
                refs.retain(|&r| Some(r) != own_tap);
                refs.sort_unstable();
                Some((refs, count, each))
            });
            let sac_others = ability.zip(o.and_then(|o| o.source)).and_then(|(a, q)| {
                let pc = permanents_part!(&a.cost).filter(|_| sacrifices_another(game, q, a))?;
                let mut refs: Vec<u16> = payers(game, me, a, q, None).into_iter().map(|p| self.r(Some(p))).collect();
                let count = (part_count!(&pc) as usize).max(1);
                let acts = if a.cost.taps() || a.cost.sacrifices_self() { 1 } else { (refs.len() / count).max(1) };
                let each = (total / acts).max(1);
                refs.sort_unstable();
                Some((refs, count, each))
            });
            taps.push(TapCost { perm, taps_self, group, others: tap_others });
            sacs.push(TapCost { perm, taps_self: sacs_self, group, others: sac_others });
        }
        (taps, sacs)
    }

    /// Permanents reserved for sacrifice by option `o`'s own cost (CR 601.2g-h, 602.2b, 701.21a).
    fn sac_reserve_of(&mut self, game: &Game, me: PlayerId, o: &ActionOption) -> SacReserve {
        let self_ref = sacrifices_itself(game, o).then(|| self.r(o.source));
        let mut others = Vec::new();
        if o.kind == ActionKind::ActivateAbility
            && let Some(active) = o.source
            && let Some(ab) = game.chars(active).abilities().nth(o.index as usize)
            && let AbilityDef::Activated(d) = game.cards.ability(ab)
            && sacrifices_another(game, active, d)
            && let Some(pc) = permanents_part!(&d.cost)
        {
            let mut refs: Vec<u16> = payers(game, me, d, active, None).into_iter().map(|p| self.r(Some(p))).collect();
            refs.sort_unstable();
            others.push((refs, (part_count!(&pc) as usize).max(1)));
        }
        SacReserve { self_ref, others }
    }

    /// Whether `srcs` (parallel to `opts`) can pay `remaining` while tapping and sacrificing each permanent at most once.
    fn resources_pay(
        &mut self,
        game: &Game,
        me: PlayerId,
        remaining: &ManaCost,
        srcs: &[PaySource],
        opts: &[Option<&ActionOption>],
        own_tap: Option<u16>,
        sac_reserve: &SacReserve,
    ) -> bool {
        let need_tap = opts.iter().any(|q| q.is_some_and(|q| taps_other(game, q)));
        let need_sac = opts.iter().any(|q| q.is_some_and(|q| sacs_other(game, q))) || sac_reserve.self_ref.is_some() || !sac_reserve.others.is_empty();
        if !need_tap && !need_sac {
            return matches!(split(game, me, remaining, Some(0), srcs), Some(Some(_)));
        }
        let (taps, sacs) = self.resource_costs(game, me, srcs, opts, own_tap);
        let plan = |s: &[PaySource]| split(game, me, remaining, Some(0), s)?.and_then(|(ow, _)| plan_payment(&ow, s));
        plan_with_resources(srcs, &taps, &sacs, sac_reserve, &plan).is_some()
    }

    /// The sources the canonical rule pays option `o` from, with parallel tap/sacrifice metadata and cost-reserved
    /// sacrifices (grain rule 2): the pool and the mana abilities on offer that the payment's restrictions admit, the
    /// creatures or artifacts it could tap, and no tapping ability of a permanent whose own `{T}` the ability pays
    /// (CR 602.2b, 601.2h) — while keeping its non-`{T}` mana abilities. Mana that pays only a filter's cost is marked
    /// [`FOR_COSTS`].
    fn pay_sources_with_resources(
        &mut self,
        game: &Game,
        me: PlayerId,
        options: &[ActionOption],
        o: &ActionOption,
    ) -> (Vec<PaySource>, Vec<TapCost>, Vec<TapCost>, SacReserve) {
        let (srcs, opts) = self.pool_and_sources(game, me, options);
        let purpose = purpose_of_option(game, o);
        let own_tap = taps_itself(game, o).then(|| self.r(o.source));
        let reserve = self.sac_reserve_of(game, me, o);
        let self_sac: Vec<bool> = opts.iter().map(|q| q.is_some_and(|q| mana_ability(game, q).is_some_and(|a| a.cost.sacrifices_self()))).collect();
        let no_double = sources_without_double_sacrifice(&srcs, &self_sac, reserve.self_ref);
        let taps_self: Vec<bool> = srcs.iter().zip(&opts).map(|(s, &q)| source_taps_self(game, s, q)).collect();
        let no_own_tap = sources_without_own_tap(&srcs, &taps_self, own_tap);
        let forages_own = |q: &ActionOption| {
            reserve.self_ref.is_some()
                && o.source.is_some_and(|active| mana_ability(game, q).is_some_and(|a| forages_only(game, me, a, active)))
        };
        let kept: Vec<(PaySource, Option<&ActionOption>)> = srcs
            .into_iter()
            .zip(opts)
            .zip(no_double.into_iter().zip(no_own_tap))
            .filter(|&((_, q), (ok_sac, ok_tap))| ok_sac && ok_tap && q.is_none_or(|q| !is_costed(game, q) && !forages_own(q)))
            .map(|(k, _)| k)
            .collect();
        let (mut pairs, others): (Vec<_>, Vec<_>) = kept.into_iter().partition(|(_, q)| q.is_none_or(|q| restriction_admits(game, q, purpose)));
        if let Some(any) = spend_any(game, me, purpose) {
            for (s, _) in &mut pairs {
                widen(std::slice::from_mut(s), Some(any));
            }
        }
        let others = others.into_iter().filter(|(_, q)| q.is_some_and(|q| pays_filters(game, q, options)));
        pairs.extend(others.map(|(s, q)| (PaySource { produces: s.produces | FOR_COSTS, ..s }, q)));
        let tap_srcs = self.tap_sources(game, me, o);
        pairs.extend(tap_srcs.into_iter().map(|s| (s, None)));
        let (srcs, opts): (Vec<PaySource>, Vec<Option<&ActionOption>>) = pairs.into_iter().unzip();
        let (taps, sacs) = self.resource_costs(game, me, &srcs, &opts, own_tap);
        (srcs, taps, sacs, reserve)
    }

    fn pay_sources(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> Vec<PaySource> {
        self.pay_sources_with_resources(game, me, options, o).0
    }

    /// The mana abilities that cost mana (CR 605.1a) and that the payment of `o` may use.
    fn filter_sources(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> Vec<CostedSource> {
        let own = taps_itself(game, o).then(|| self.r(o.source));
        let open: Vec<ActionOption> = options.iter().filter(|q| !sacrifices_activated(game, me, q, o)).cloned().collect();
        let mut out = self.costed_sources(game, me, &open, purpose_of_option(game, o), true);
        out.retain(|c| own != Some(c.source) || !c.taps);
        out
    }

    /// The mana abilities of `costed_parts`, ascending by ref; with `sacrificing`, those that sacrifice their source too.
    fn costed_sources(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], purpose: PayFor, sacrificing: bool) -> Vec<CostedSource> {
        let mut out = Vec::new();
        for q in options {
            let Some((a, (costs, yields))) = mana_ability(game, q).and_then(|a| Some((a, costed_parts(game, q, a)?))) else { continue };
            let Some(s) = q.source else { continue };
            if (a.cost.sacrifices_self() && !sacrificing) || summoning_sick_tap(game, s, a) || !condition_holds(game, me, q.source, a) || !restriction_admits(game, q, purpose) {
                continue;
            }
            let taps = a.cost.taps() || a.cost.sacrifices_self();
            let once = taps || game.cards.get(game.state.obj(s).card).text.contains("only once each turn");
            let source = self.r(q.source);
            out.extend(costs.into_iter().map(|cost| CostedSource { source, creature: is_creature(game, s), cost, yields: yields.clone(), taps, cap: if once { 1 } else { 4 } }));
        }
        out.sort_by_key(|s| s.source);
        out
    }

    /// Whether `costs`, paid together, have a payable plan for option `o` with `have` life; `None` outside the rule.
    fn can_pay(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption, costs: &[&ManaCost], x: u32, have: i64) -> Option<bool> {
        let (mut base, mut flex) = (Owed::default(), Vec::new());
        for (i, cost) in costs.iter().enumerate() {
            let (o, f) = owed(cost, Some(if i == 0 { x } else { 0 }))?;
            for c in 0..5 {
                base.colored[c] += o.colored[c];
            }
            base.colorless += o.colorless;
            base.generic += o.generic;
            flex.extend(f);
        }
        let (srcs, taps, sacs, reserve) = self.pay_sources_with_resources(game, me, options, o);
        let filters = self.filter_sources(game, me, options, o);
        Some(has_payable_plan_with_resources(&base, &flex, &srcs, &taps, &sacs, &reserve, &filters, have))
    }

    /// The sources (by ref) the payment `steps` has still to activate once `now` is activated: its own source too when
    /// more of its units are planned than one activation adds.
    fn still_to_activate(&mut self, game: &Game, steps: &[(usize, Option<usize>)], opts: &[Option<&ActionOption>], now: &ActionOption) -> Vec<u16> {
        let each = mana_ability(game, now).map_or(1, |a| mana_added(a).saturating_sub(mana_spent(a)).max(1)) as usize;
        let sources: Vec<ObjectId> = steps.iter().filter_map(|&(i, _)| opts[i]).filter(|o| o.kind != ActionKind::AssignMana).filter_map(|o| o.source).collect();
        let own = sources.iter().filter(|&&s| Some(s) == now.source).count();
        sources.into_iter().filter(|&s| Some(s) != now.source || own > each).map(|s| self.r(Some(s))).collect()
    }

    /// `action`, the activation of mana ability `o` in a payment, with the objects its cost takes: no decision, but
    /// chosen by the contract (`canon.rs`, grain rule 2; `canon_map::given_up`) and written as `G` records.
    fn take_objects(&mut self, game: &Game, me: PlayerId, o: &ActionOption, waits: &[u16], mut action: Action) -> Action {
        // What is paid for needs its own source too, if its cost taps or sacrifices it.
        let waits: Vec<u16> = waits.iter().copied().chain(self.own_sac).chain(self.own_tap).collect();
        self.taking = o.source.map(|s| (s, waits.clone()));
        let n = o.targets_required as usize;
        if n == 0 || mana_ability(game, o).is_none_or(|a| permanents_part!(&a.cost).is_none()) {
            return action;
        }
        let fits: Vec<(u16, Target)> = o.target_candidates.iter().map(|t| (self.r(t.object()), *t)).collect();
        let refs: Vec<u16> = fits.iter().map(|f| f.0).collect();
        if let Some(taken) = given_up(&refs, n, &waits) {
            self.note_given(me, o.source, taken.iter().map(|&i| refs[i]));
            action.targets = taken.iter().map(|&i| fits[i].1).collect();
        }
        action
    }

    fn note_given(&mut self, me: PlayerId, source: Option<ObjectId>, taken: impl Iterator<Item = u16>) {
        let source = self.r(source);
        for t in taken {
            let line = format!("G\t{}\t{}\t{}\t{source}\t{t}", self.sess.game, self.sess.k, me.0);
            self.sess.side(&line);
        }
    }

    /// The answer to a pick partner B asks as the cost of the mana ability just activated ([`Self::taking`]), one card
    /// at a time by the same rule; `None` for any other pick.
    fn taken_cards(&mut self, game: &Game, me: PlayerId, source: ObjectId, request: &Request) -> Option<Answer> {
        let (_, waits) = self.taking.take().filter(|t| t.0 == source)?;
        let mut chosen: Vec<ObjectId> = Vec::new();
        loop {
            let (cards, v) = selection_verdict(game, request, &chosen)?;
            let open: Vec<ObjectId> = cards.iter().enumerate().filter(|&(i, c)| v.addable.get(i) && !chosen.contains(c)).map(|(_, &c)| c).collect();
            if v.complete || open.is_empty() {
                let refs: Vec<u16> = chosen.iter().map(|&c| self.r(Some(c))).collect();
                self.note_given(me, Some(source), refs.into_iter());
                return v.complete.then_some(Answer::Cards(chosen));
            }
            let refs: Vec<u16> = open.iter().map(|&c| self.r(Some(c))).collect();
            chosen.push(open[given_up(&refs, 1, &waits)?[0]]);
        }
    }

    /// The next step of a payment that needs a costed source: its next tap, or the floating mana its own cost takes.
    fn costed_step(&mut self, game: &Game, me: PlayerId, options: &[ActionOption]) -> Option<Answer> {
        let mut run = self.costed_run.take()?;
        if let Some(c) = run.paying {
            let can: Vec<usize> = options.iter().filter(|o| o.kind == ActionKind::AssignMana).filter_map(|o| o.mana.map(|m| m as usize)).collect();
            let (left, later) = (floats(game, me), run.to_come(Some(&c)));
            let plan = |srcs: &[PaySource]| split(game, me, &run.cost, Some(0), srcs)?.and_then(|(ow, _)| plan_payment(&ow, srcs));
            if let Some(m) = spend_on_costed(&left, &can, &later, &plan)
                && let Some(o) = options.iter().find(|o| o.kind == ActionKind::AssignMana && o.mana.is_some_and(|k| k as usize == m))
            {
                self.costed_run = Some(run);
                return Some(Answer::Act(Action::of(o)));
            }
            run.paying = None;
        }
        if run.taps.is_empty() {
            // The last source's own cost may still need a tap the plan did not foresee: its colours are asked after that.
            self.costed_last = Some(run);
            return None;
        }
        let t = run.taps.remove(0);
        let at: Vec<&ActionOption> = options.iter().filter(|o| mana_ability(game, o).is_some() && is_costed(game, o) == t.costed && o.source.is_some_and(|s| self.refs.get(s) == Some(t.source))).collect();
        let makes = |o: &ActionOption, c| mana_ability(game, o).is_some_and(|a| produces(a) & bit(c) != 0);
        let ways: Vec<TapWay> = at
            .iter()
            .map(|o| TapWay {
                sacrifices: !run.sacrificing && sacrifices(game, o),
                pays: restriction_admits(game, o, run.purpose) || pays_filters(game, o, options),
                makes: t.sym.is_none_or(|c| makes(o, c)),
                adds: mana_ability(game, o).map_or(0, |a| multi_units(game, me, o.source, a) as usize),
            })
            .collect();
        let o = at[way_to_tap(&ways)?];
        run.paying = t.costed.then_some(t);
        let waits: Vec<u16> = run.taps.iter().map(|t| t.source).collect();
        self.wanted = t.sym;
        let action = self.take_objects(game, me, o, &waits, mana_action(o, t.sym));
        self.costed_run = Some(run);
        Some(Answer::Act(action))
    }

    /// The colours of the mana a costed source of the payment adds (CR 605.3b): no decision, the plan's
    /// (`canon_map::spread_units`). `None` outside such a payment.
    fn planned_colors(&mut self, game: &Game, me: PlayerId, choices: ColorSet, count: u32) -> Option<Answer> {
        let plain = self.units_for.take();
        let last = self.costed_last.take().filter(|_| count > 1);
        let costed = self.costed_run.as_ref().or(last.as_ref()).filter(|r| !r.costed.is_empty());
        let (cost, floating, later) = match (costed, plain) {
            (Some(run), _) => (run.cost.clone(), floats(game, me), run.to_come(None)),
            // The pool's units have been taken off what is owed, or are among the sources.
            (None, Some((cost, later))) if count > 1 => (cost, [0; 6], later),
            _ => return None,
        };
        let mut cols: Vec<Color> = choices.iter().collect();
        // Two colours are printed in the order of their hybrid symbol.
        if let [a, b] = cols[..] && Flex::hybrid(a as usize, b as usize) != Flex::Hybrid(a as usize, b as usize) {
            cols.reverse();
        }
        let bits: Vec<u8> = cols.iter().map(|&c| bit(c as usize)).collect();
        let plan = |srcs: &[PaySource]| split(game, me, &cost, Some(0), srcs)?.and_then(|(ow, _)| plan_payment(&ow, srcs));
        let picked = spread_units(&bits, count as usize, &floating, &later, &plan);
        // Its own cost is paid by now.
        if let Some(run) = &mut self.costed_run {
            run.paying = None;
        }
        Some(Answer::Colors(picked.into_iter().map(|i| cols[i]).collect()))
    }

    /// What partner B asks for a cast it lists from a zone other than the hand, where the card's own cost is not what
    /// is paid: a foretold card costs its foretell cost (CR 702.143a), a plotted one nothing (CR 702.170d). Read off a
    /// copy of the game that begins the cast, cost changes included; `None` when it asks for something else first.
    fn asked_cost(&self, game: &Game, me: PlayerId, o: &ActionOption) -> Option<ManaCost> {
        let mut copy = game.clone();
        let id = copy.pending()?.id;
        copy.answer(id, me, Answer::Act(crate::first_filled(o))).ok()?;
        match copy.pending().map(|r| &r.kind) {
            Some(RequestKind::PayCosts { announcing: false, remaining, .. }) => Some(remaining.clone()),
            // The spell is cast with nothing asked (two triggers hear it, in the second case).
            Some(RequestKind::Priority { .. } | RequestKind::OrderTriggers { .. }) => Some(ManaCost::ZERO),
            // A trigger that heard the cast asks for its target ("whenever a player casts a red spell, you may pay {3}. If
            // you do, untap target permanent"): the spell is on the stack, nothing paid (a plotted card, CR 702.170d).
            Some(RequestKind::ChooseTarget { source, .. }) if Some(*source) != o.source => Some(ManaCost::ZERO),
            _ => None,
        }
    }

    /// Whether `cost` of option `o` has a payable plan from `options` and the seat's pool (`canon_map::has_payable_plan`).
    /// A spell with `{X}` is checked at `X = 0` (CR 107.3, 601.2f), or at candidate target mana values when its text
    /// ties `X` to a target's mana value (CR 601.2b-c). When `report` is true, a cost outside the payment rule records
    /// an `Unencodable` exception.
    fn plan_payable(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption, cost: ManaCost, report: bool) -> bool {
        let (srcs, taps, sacs, reserve) = self.pay_sources_with_resources(game, me, options, o);
        let filters = self.filter_sources(game, me, options, o);
        let xs = match (cost.x > 0, o.source) {
            (true, Some(s)) => {
                let q: &dyn Query = game;
                let mvs: Vec<u32> = o.target_candidates.iter().filter_map(|t| t.object()).map(|t| q.mana_value(t)).collect();
                let text = game.cards.get(game.state.obj(s).card).text;
                match fixed_x_values(text, &mvs) {
                    Some(xs) => xs,
                    None if x_is_a_targets(text) && o.kind == ActionKind::CastSpell => (0..=MAX_X.min(16)).filter(|&x| x_has_target(game, me, o, x)).collect(),
                    None => vec![0],
                }
            }
            _ => vec![0],
        };
        let have = game.state.players.get(usize::from(me.0)).map_or(0, |pl| i64::from(pl.life));
        for x in xs {
            let Some((base, flex)) = owed(&cost, Some(x)) else {
                if report {
                    self.sess.exception(ExceptionClass::Unencodable, "cost outside the payment rule");
                }
                return false;
            };
            if has_payable_plan_with_resources(&base, &flex, &srcs, &taps, &sacs, &reserve, &filters, have) {
                return true;
            }
        }
        false
    }

    /// Whether the canonical rule pays the option's cost from the pool and the mana abilities on offer.
    fn affordable(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> bool {
        // A static free-cast permission from the hand has its cost asked of a copy too: nothing to pay (CR 118.9, 601.2b).
        let free_hand = o.kind == ActionKind::CastSpell && o.index == 0 && o.paid_by.as_ref().or(o.granted_by.as_ref()).is_some_and(|g| grants_free_hand_cast(game.cards.get(game.state.obj(g.object).card).text));
        let asked = (o.kind == ActionKind::CastSpell && o.index == 0 && ((o.granted_by.is_some() && !o.source.is_some_and(|s| game.state.zone(Zone::hand(me)).contains(&s))) || free_hand))
            .then(|| self.asked_cost(game, me, o))
            .flatten();
        let Some(cost) = asked.or_else(|| cost_of(game, o).and_then(|c| with_choice(game, me, o, c)).map(|c| changed_cost(game, me, o, c))) else {
            return false;
        };
        self.plan_payable(game, me, options, o, cost, true)
    }

    /// Writes a `J` record where the cost of cast `o` is the known fault #6130 of partner B's data and it matters: the cast is
    /// `left_out` at the printed cost though partner B's own would be paid, or it is made and partner B asks one mana less
    /// than printed (the source gaussian taps for it stays untapped, so the boards differ from there on).
    fn note_short_cost(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption, left_out: bool) {
        let Some(s) = o.source.filter(|_| o.kind == ActionKind::CastSpell && o.index == 0 && o.paid_by.is_none() && o.granted_by.is_none()) else { return };
        let def = game.cards.get(game.state.obj(s).card);
        if short_cost(def.name, &def.cost) == 0 {
            return;
        }
        let cost = changed_cost(game, me, o, def.cost);
        if !left_out || self.plan_payable(game, me, options, o, cost, false) {
            let source = self.refs.get(s).unwrap_or(REF_NONE);
            self.sess.side(&worked_round_line(self.sess.game, self.sess.k, 6130, me.0, source));
        }
    }

    /// Writes an `N` line for play `rec`, on partner B's list and left out of the record because the payment rule finds
    /// no plan for it: with 1 where a copy of the game finds a payment, else 0 ("not shown", never "cannot pay").
    fn left_out(&mut self, game: &Game, p: &Policy, me: PlayerId, o: &ActionOption, rec: &OptRec) {
        if self.sess.verbose {
            let found = payment_found(game, p, me, o, rec.kicked, &mut self.tried);
            // Read, not made: a ref given here would change the refs of later objects.
            let source = o.source.and_then(|s| self.refs.get(s)).unwrap_or(REF_NONE);
            let line = left_out_line(self.sess.game, self.sess.k, game.state.turn.number as u16, me.0, &OptRec { source, ..*rec }, found);
            self.sess.side(&line);
        }
    }

    /// Mana abilities `me` can activate during a payment (CR 601.2g, 605.3a), with net-positive mana abilities
    /// whose own mana cost cannot actually be paid from the real pool and payable sources filtered out (since
    /// `payment_mana_options_with_mana_to_spare` evaluates them with an inflated pool).
    fn payable_mana_options(&mut self, game: &Game, me: PlayerId) -> Vec<ActionOption> {
        let raw = payment_mana_options_with_mana_to_spare(game, me);
        let (mut kept, mut paid): (Vec<ActionOption>, Vec<ActionOption>) = raw
            .into_iter()
            .partition(|o| mana_ability(game, o).is_none_or(|a| mana_spent(a) == 0 || !adds_more_than_it_costs(a)));
        loop {
            let before = kept.len();
            let mut rest = Vec::new();
            for o in paid {
                let ok = mana_ability(game, &o).is_some_and(|a| {
                    let cost = changed_cost(game, me, &o, a.cost.mana);
                    self.plan_payable(game, me, &kept, &o, cost, false)
                });
                if ok {
                    kept.push(o);
                } else {
                    rest.push(o);
                }
            }
            paid = rest;
            if kept.len() == before {
                break;
            }
        }
        kept
    }

    /// Whether `source`'s madness cost has a payable plan now (CR 702.35a-b, 601.2f-h): its madness cost with
    /// cost changes applied, checked against `me`'s real pool and currently payable mana abilities.
    fn madness_affordable(&mut self, game: &Game, me: PlayerId, source: ObjectId) -> bool {
        let Some(raw) = game.cards.get(game.state.obj(source).card).madness else { return false };
        self.follow(game);
        let cast_opt = ActionOption::on(ActionKind::CastSpell, source, 0);
        let cost = changed_cost(game, me, &cast_opt, raw);
        let opts = self.payable_mana_options(game, me);
        self.plan_payable(game, me, &opts, &cast_opt, cost, true)
    }

    /// Which {2/c} symbols of the chosen option's cost gaussian pays with generic mana, then which Phyrexian ones with
    /// life, in the order partner B asks them (by colour, CR 107.4e, 107.4f): the split's way for each (`flex_split`), for
    /// the answers to its `PayGeneric` and `PayLife` modes requests.
    fn flex_ways(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> Vec<bool> {
        let Some(cost) = cost_of(game, o).map(|c| changed_cost(game, me, o, c)) else { return Vec::new() };
        let twos = cost.twobrid.iter().map(|&n| n as usize).sum::<usize>();
        let n = twos + cost.phyrexian.iter().map(|&n| n as usize).sum::<usize>();
        if n == 0 {
            return Vec::new();
        }
        let mut srcs = self.pay_sources(game, me, options, o);
        srcs.retain(|s| s.produces & FOR_COSTS == 0);
        match split_ways(game, me, &[&cost], Some(0), &srcs) {
            Some(Some((_, _, ways))) if ways.len() >= n => ways[ways.len() - n..].iter().map(|&w| w == 1).collect(),
            _ => Vec::new(),
        }
    }

    /// How often the seat can pay the multikicker or squad cost of cast `o` (CR 702.33c, 702.157a) beside its cost, from 0 up;
    /// `None` for a card without one, or with one that is not mana alone.
    fn payable_kicks(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> Option<Vec<u32>> {
        let kick = game.cards.get(game.state.obj(o.source?).card).kicker.as_ref().filter(|k| o.kind == ActionKind::CastSpell && k.multi && !k.waterbend && k.extra.is_none())?;
        let cost = cost_of(game, o).filter(|c| c.x == 0).map(|c| changed_cost(game, me, o, c))?;
        let have = i64::from(game.state.player(me).life);
        let pays = |c: &mut Self, n: u32| c.can_pay(game, me, options, o, &[vec![&cost], vec![&kick.cost; n as usize]].concat(), 0, have) == Some(true);
        Some((0..=MAX_X).take_while(|&n| n == 0 || pays(self, n)).collect())
    }

    /// The values of `X` the pool and the mana abilities on offer can pay for the option's cost, only those with a
    /// target where the target's mana value is `X` and that stand in partner B; returns [`XProbe::NoneStand`] when
    /// the play announces `X` and no value stands, or [`XProbe::NoX`] when no `X` is probed here.
    fn payable_x(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> XProbe {
        // A play with no X to announce needs no copy of the game: the copies a long game's free abilities asked for
        // here took longer than the game's time limit (a {0} ability activated some 180 times).
        if !announces_x(game, o) {
            return XProbe::NoX;
        }
        // The bounds of the announcement partner B asks for, on a copy of the game: no more than the legal targets of an
        // "X target" (CR 601.2c), and the X of a cost no mana symbol shows ("tap X untapped artifacts", CR 601.2b).
        let base_stack = game.state.stack.len();
        let mut copy = game.clone();
        let Some(asked) = copy.pending().map(|r| r.id) else { return XProbe::NoX };
        let begun = copy.answer(asked, me, Answer::Act(first_filled(o))).is_ok();
        let range = match copy.pending().map(|r| &r.kind) {
            // Partner B takes back a spell announced with more targets than there are.
            Some(RequestKind::PayCosts { announcing: true, least, most, .. }) if begun => Some((*least, (*most).min(MAX_X))),
            _ => None,
        };
        let rolled_back = !begun || matches!(copy.pending().map(|r| &r.kind), Some(RequestKind::Priority { .. }) | None) && copy.state.stack.len() <= base_stack;
        if o.kind == ActionKind::ActivateAbility && cost_of(game, o).is_some_and(|c| c.x == 0) {
            let Some((lo, hi)) = range else { return if rolled_back { XProbe::NoneStand } else { XProbe::NoX } };
            let all: Vec<u32> = (lo..=hi).collect();
            let Some(b) = standing_x_values(&all, lo, hi, |x| x_announcement_stands(&copy, me, x, base_stack)) else { return XProbe::NoneStand };
            let mana = self.mana_taps_of_x(game, me, options, o);
            let most = b.last().map_or(0, |&x| x.saturating_sub(mana));
            let kept: Vec<u32> = b.into_iter().filter(|&x| x <= most).collect();
            return if kept.is_empty() { XProbe::NoneStand } else { XProbe::Values(kept, true) };
        }
        // The X only the additional cost names has the bounds partner B asks for alone: no mana to pay for it.
        if o.kind == ActionKind::CastSpell && cost_of(game, o).is_none_or(|c| c.x == 0) {
            let Some((lo, hi)) = range else { return if rolled_back { XProbe::NoneStand } else { XProbe::NoX } };
            let all: Vec<u32> = (lo..=hi).collect();
            return match standing_x_values(&all, lo, hi, |x| x_announcement_stands(&copy, me, x, base_stack)) {
                Some(kept) => XProbe::Values(kept, true),
                None => XProbe::NoneStand,
            };
        }
        if cost_of(game, o).filter(|c| c.x > 0).is_none() {
            return XProbe::NoX;
        }
        let have = game.state.players.get(usize::from(me.0)).map_or(0, |pl| i64::from(pl.life));
        let tied = o.kind == ActionKind::CastSpell && o.source.is_some_and(|s| x_is_a_targets(game.cards.get(game.state.obj(s).card).text));
        let mut xs = Vec::new();
        for x in 0..=MAX_X {
            // The total cost holds X's value before a reduction is taken off it (CR 601.2f, 107.3): a reduction
            // larger than the generic part the card prints pays for X too.
            let Some(cost) = cost_of(game, o).map(|mut c| {
                c.generic += u32::from(c.x) * x;
                c.x = 0;
                changed_cost(game, me, o, c)
            }) else {
                return XProbe::NoX;
            };
            let Some(ok) = self.can_pay(game, me, options, o, &[&cost], 0, have) else { return XProbe::NoX };
            if !ok {
                break;
            }
            xs.push(x);
        }
        let checked = if let Some((lo, hi)) = range {
            let Some(kept) = standing_x_values(&xs, lo, hi, |x| x_announcement_stands(&copy, me, x, base_stack)) else { return XProbe::NoneStand };
            xs = kept;
            true
        } else {
            false
        };
        if tied {
            xs.retain(|&x| x_has_target(game, me, o, x));
        }
        if xs.is_empty() { XProbe::NoneStand } else { XProbe::Values(xs, checked) }
    }

    /// How many of the permanents that "tap X untapped [permanents]" could take the mana of ability `o`'s cost has to come
    /// from: mana abilities are activated first (CR 602.2b, 601.2g), so those are tapped when the rest is paid (601.2h).
    fn mana_taps_of_x(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> u32 {
        // "Tap X untapped [permanents]": the part that taps permanents chosen, X its number.
        let tap_x = o.source.and_then(|s| game.chars(s).abilities().nth(o.index as usize)).and_then(|a| match game.cards.ability(a) {
            AbilityDef::Activated(a) => permanents_part!(&a.cost).filter(|p| p.x && p.rule.does.chosen_verb() == "Tap").map(|p| (p, a)),
            _ => None,
        });
        let (Some((part, def)), Some(source), Some(cost)) = (tap_x, o.source, cost_of(game, o)) else { return 0 };
        let asker = ability_asker(game, source, me, def);
        let query: &dyn Query = game;
        let fits: Vec<ObjectId> = game.state.zone(Zone::BATTLEFIELD).iter().copied().filter(|&c| game.state.obj(c).controller == me && part_admits!(query, &asker, &part, c)).collect();
        let fits: Vec<u16> = fits.into_iter().map(|c| self.r(Some(c))).collect();
        let cost = changed_cost(game, me, o, cost);
        let mut srcs = self.pay_sources(game, me, options, o);
        srcs.retain(|s| s.produces & FOR_COSTS == 0);
        let (with, without): (Vec<PaySource>, Vec<PaySource>) = srcs.iter().copied().partition(|s| fits.contains(&s.source));
        let plan = |srcs: &[PaySource]| split(game, me, &cost, Some(0), srcs)?.and_then(|(ow, _)| plan_payment(&ow, srcs));
        if with.is_empty() || plan(&without).is_some() {
            return 0;
        }
        plan(&srcs).map_or(0, |steps| steps.iter().filter(|s| fits.contains(&srcs[s.0].source)).count() as u32)
    }

    /// The sets of modes (a bit each) of a cast whose modes have costs of their own (spree, CR 702.172a; tiered, CR
    /// 702.183a) that the seat can pay for, with the rest of the cost (CR 601.2b, 601.2f); `None` for any other option.
    fn payable_modes(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> Option<Vec<u32>> {
        if o.kind != ActionKind::CastSpell {
            return None;
        }
        let modes = game.cards.get(game.state.obj(o.source?).card).modal?.modes;
        if modes.len() > 8 || modes.iter().all(|m| m.cost.is_zero()) {
            return None;
        }
        let cost = cost_of(game, o).map(|c| changed_cost(game, me, o, c))?;
        let have = i64::from(game.state.player(me).life);
        // A mode with no legal target for it cannot be chosen (CR 700.2a): the request on a copy of the game says which can.
        let mut copy = game.clone();
        let asked = copy.pending().map(|r| r.id)?;
        copy.answer(asked, me, Answer::Act(first_filled(o))).ok()?;
        let eligible = match copy.pending().map(|r| &r.kind) {
            Some(RequestKind::ChooseModes { eligible, .. }) => eligible.iter().fold(0u32, |m, &i| m | 1 << i),
            _ => u32::MAX,
        };
        let mut sets = Vec::new();
        for set in (1..1u32 << modes.len()).filter(|s| s & !eligible == 0) {
            let parts: Vec<&ManaCost> = std::iter::once(&cost).chain(modes.iter().enumerate().filter(|(i, _)| set >> i & 1 == 1).map(|(_, m)| &m.cost)).collect();
            if self.can_pay(game, me, options, o, &parts, 0, have)? {
                sets.push(set);
            }
        }
        Some(sets)
    }

    /// The announcement of a cast's `X` as gaussian poses it: a `NUMBER` pick over the values the seat can
    /// pay. `None` (answered natively) when no cast with an `{X}` was chosen.
    fn announce_x(&mut self, game: &Game, purpose: u64, me: PlayerId) -> Option<Answer> {
        if let Some(x) = self.x_announced.take() {
            return Some(Answer::Announce(x));
        }
        let mut xs = self.x_values.take()?;
        // A choice made before the announcement (e.g. a modal spell's modes, CR 601.2b, 700.2c) fixes which
        // targets X counts, so filter the payable values against partner B's live announcement request.
        if !self.counts_kicks
            && !self.x_checked
            && let Some(RequestKind::PayCosts { announcing: true, least, most, .. }) = game.pending().map(|r| &r.kind)
        {
            xs = standing_x_values(&xs, *least, *most, |x| x_announcement_stands(game, me, x, self.base_stack))?;
        }
        // A cost paid any number of times that can be paid once alone is a yes or no, as gaussian asks it.
        if self.counts_kicks && xs == [0, 1] {
            let yes = matches!(self.may(game, me, purpose)?, Answer::Yes);
            return Some(Answer::Announce(u32::from(yes)));
        }
        let recs: Vec<OptRec> = xs.into_iter().map(|x| OptRec { kind: act::NUMBER, mode: x as u16, ..OptRec::default() }).collect();
        let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, &at(game)).unwrap_or(0);
        if purpose >> 56 == u64::from(act::CAST) && !self.counts_kicks {
            self.cast_x.insert((purpose >> 40) as u16, u32::from(recs[i].mode));
        }
        Some(Answer::Announce(u32::from(recs[i].mode)))
    }

    /// A target as a record; `None` for `Target::None` and `Target::Ability` (F4), which the contract has no ref
    /// for: encoded as `REF_NONE`, two different targets would read alike.
    pub(crate) fn target_rec(&mut self, game: &Game, t: &Target) -> Option<OptRec> {
        let (target, owner) = match t {
            Target::Player(q) => (seat_ref(q.0), None),
            Target::Object(id) => (self.r(Some(*id)), owner_of(game, *id)),
            Target::None | Target::Ability(_) => return None,
        };
        Some(OptRec { kind: act::TARGET, target, owner, ..OptRec::default() })
    }

    /// The purpose of a target choice: the asking act of the cast or activation being paid for, its source
    /// ref and its owner flag. `0` when no cast or activation is in progress (grain rule 10).
    fn paying_purpose(&mut self, game: &Game, p: &Policy) -> u64 {
        match p.paying {
            Some(s) => purpose_of(p.paying_act, self.r(Some(s)), owner_of(game, s)),
            None => 0,
        }
    }

    /// The purpose of the targets `source` asks for (grain rule 10): the cast's or activation's being made; `CAST` for a
    /// spell cast as something resolves (CR 608.2g); else a triggered ability's put on the stack, `ORDER`. A cast's
    /// targets come before its payment (CR 601.2c, 601.2g), so what its source asks after is a trigger's ("when you cast
    /// this spell"). A special action has no targets (CR 116.2): what its permanent asks for is a trigger's too.
    fn target_purpose(&mut self, game: &Game, p: &Policy, source: ObjectId) -> u64 {
        let paying = p.paying_act != act::SPECIAL && self.is_paying(game, p, source);
        if paying && !self.payment_begun {
            return self.paying_purpose(game, p);
        }
        let free = !paying && game.state.zone(Zone::STACK).contains(&source);
        {
            let r = self.r(Some(source));
            // No ref, no owner flag (a command-zone source reads as gaussian's candidate for it does).
            purpose_of(if free { act::CAST } else { act::ORDER }, r, if r == REF_NONE { None } else { owner_of(game, source) })
        }
    }

    /// Canonical ref of `t` without minting a new ref: `seat_ref` for a player, `self.refs.get` for an object.
    fn target_canon_ref(&self, t: &Target) -> Option<u16> {
        match t {
            Target::Player(q) => Some(seat_ref(q.0)),
            Target::Object(id) => self.refs.get(*id),
            Target::None | Target::Ability(_) => None,
        }
    }

    /// Drops illegal candidates from a spell cast's target list: the spell itself (CR 115.5) and, when the
    /// source's text marks this target instance as "other target" / "another target", the targets already
    /// chosen for earlier instances of the same cast (CR 115.3, 601.2c).
    fn filter_cast_candidates(&self, game: &Game, purpose: u64, source: Option<ObjectId>, left: Vec<Target>) -> Vec<Target> {
        let dec = OptRec::decode(purpose);
        if dec.kind != act::CAST {
            return left;
        }
        let (slot, prior): (usize, &[u16]) = match &self.cast_targets {
            Some((p, n, refs)) if *p == purpose => (*n, refs.as_slice()),
            _ => (0, &[]),
        };
        let exclude_prior = source
            .and_then(|s| game.state.objects.get(s.index()))
            .is_some_and(|o| target_excludes_earlier(game.cards.get(o.card).text, slot));
        let cand_refs: Vec<Option<u16>> = left.iter().map(|t| self.target_canon_ref(t)).collect();
        let keep = filter_cast_targets(&cand_refs, Some(dec.source), prior, exclude_prior);
        left.into_iter()
            .zip(keep)
            .filter_map(|(t, k)| {
                let is_self_id = source.is_some_and(|s| matches!(t, Target::Object(id) if id == s));
                (k && !is_self_id).then_some(t)
            })
            .collect()
    }

    /// Records the targets chosen for one targeting instance of the spell cast in progress so later
    /// "other target" / "another target" instances can exclude them (CR 115.3, 601.2c).
    fn record_cast_targets(&mut self, purpose: u64, chosen: &[Target]) {
        if OptRec::decode(purpose).kind != act::CAST {
            return;
        }
        let picked: Vec<u16> = chosen.iter().filter_map(|t| self.target_canon_ref(t)).collect();
        match &mut self.cast_targets {
            Some((p, n, refs)) if *p == purpose => {
                *n += 1;
                refs.extend(picked);
            }
            slot => {
                *slot = Some((purpose, 1, picked));
            }
        }
    }

    /// Picks `n` of `candidates` one decision each, the chosen one leaving the list. `least` is the engine's
    /// minimum: once that many are picked, the records gain a `DONE` that declines the rest, so a legal
    /// "fewer than the maximum" is encodable (the contract's decline record, `parity/golden/policy.tsv`).
    /// `None` when a candidate has no record (F4): the `X` line is written and the caller answers natively.
    fn pick_targets(&mut self, game: &Game, me: PlayerId, purpose: u64, mut left: Vec<Target>, least: usize, n: usize, as_pick: bool, at: &At) -> Option<Vec<Target>> {
        let mut chosen = Vec::new();
        for _ in 0..n.min(left.len()) {
            let Some(mut recs) = left
                .iter()
                .map(|t| {
                    self.target_rec(game, t).map(|r| {
                        if as_pick {
                            OptRec { kind: act::PICK, source: r.target, owner: r.owner, ..OptRec::default() }
                        } else {
                            r
                        }
                    })
                })
                .collect::<Option<Vec<OptRec>>>()
            else {
                self.sess.exception(ExceptionClass::Unencodable, "target with no ref");
                return None;
            };
            let may_decline = chosen.len() >= least;
            if may_decline {
                recs.push(OptRec::new(act::DONE));
            }
            let i = self.sess.decide(me.0, kind::CHOOSE, purpose, &recs, at).unwrap_or(0);
            if recs[i].kind == act::DONE {
                break;
            }
            chosen.push(left.remove(i));
        }
        Some(chosen)
    }

    /// A total divided among the targets chosen for it (CR 601.2d) as the contract's `DIVISION`: one point each, then
    /// one `ASSIGN` decision per point left.
    fn divided(&mut self, game: &Game, me: PlayerId, purpose: u64, targets: &[Target], total: u32, at: &At) -> Answer {
        let recs: Vec<OptRec> = targets.iter().map(|t| OptRec { kind: act::ASSIGN, ..self.target_rec(game, t).unwrap_or_default() }).collect();
        let mut got = vec![1u32; targets.len()];
        for _ in 0..total.saturating_sub(targets.len() as u32) {
            let Some(i) = self.sess.decide(me.0, kind::DIVISION, purpose, &recs, at) else { break };
            got[i] += 1;
        }
        Answer::Divided(targets.iter().copied().zip(got).collect())
    }

    fn filled(&mut self, game: &Game, me: PlayerId, o: &ActionOption, left: Vec<Target>, purpose: u64, at: &At) -> Action {
        let mut a = Action::of(o);
        let left = self.filter_cast_candidates(game, purpose, o.source, left);
        if o.targets_required > 0 && !left.is_empty() {
            // `targets_required` is the maximum; the minimum is the same, or 0 when `targets_optional` (F5), and
            // then the records carry the decline record from the first pick on.
            let n = o.targets_required as usize;
            let least = if o.targets_optional { 0 } else { n };
            a.targets = match self.pick_targets(game, me, purpose, left, least, n, false, at) {
                Some(t) => {
                    self.record_cast_targets(purpose, &t);
                    t.into_iter().collect()
                }
                None => first_filled(o).targets,
            };
        }
        if let Some(c) = o.color_choices.iter().next() {
            a.color = Some(c);
        }
        a
    }

    fn priority(&mut self, game: &Game, p: &mut Policy, me: PlayerId, options: &[ActionOption], st: &mut GameStats) -> Answer {
        p.paying = None;
        self.x_values = None;
        self.x_checked = false;
        self.kick_pending = false;
        self.own_tap = None;
        self.own_sac = None;
        self.sac_reserve = SacReserve::default();
        self.payment_begun = false;
        self.cast_targets = None;
        self.yields.clear();
        self.flex_ways.clear();
        self.x_announced = None;
        self.follow(game);
        let turn = game.state.turn.number;
        let at = at(game);
        let mut recs = vec![OptRec::new(act::PASS)];
        let mut from: Vec<Option<&ActionOption>> = vec![None];
        let mut from_x: Vec<Option<(Vec<u32>, bool)>> = vec![None];
        for o in options {
            let (k, ability) = match o.kind {
                ActionKind::PlayLand => (act::PLAY_LAND, 0),
                ActionKind::CastSpell => (act::CAST, cast_x(game, o)),
                ActionKind::ActivateAbility if mana_ability(game, o).is_none() => {
                    // The engine's `index` counts every ability of the object; the contract's ACTIVATE
                    // ordinal counts only the activated, non-mana ones.
                    let Some(source) = o.source else { continue };
                    // Turning a permanent face up, plotting and foretelling are `SPECIAL` actions (`x` the
                    // special-action ordinal), not abilities: they leave the activated-ability ordinal.
                    if let Some(ability) = game.chars(source).abilities().nth(o.index as usize)
                        && let Some(ord) = special_ordinal(game, ability)
                    {
                        if special_cost_of(game, o).is_none() {
                            if !unpayable(game, me, o) {
                                self.sess.exception(ExceptionClass::Unencodable, "special action cost outside the payment rule");
                            }
                            continue;
                        }
                        (act::SPECIAL, ord)
                    } else {
                    let kinds: Vec<bool> = game
                        .chars(source)
                        .abilities()
                        .map(|a| matches!(game.cards.ability(a), AbilityDef::Activated(d) if !d.is_mana_ability()) && special_ordinal(game, a).is_none())
                        .collect();
                    match ability_ordinal(&kinds, o.index as usize) {
                        Some(ord) => (act::ACTIVATE, ord),
                        None => {
                            self.sess.exception(ExceptionClass::Unencodable, "activated ability ordinal");
                            continue;
                        }
                    }
                    }
                }
                ActionKind::ActivateAbility | ActionKind::AssignMana => continue,
                _ => {
                    self.sess.exception(ExceptionClass::Unencodable, "action kind");
                    continue;
                }
            };
            // A permission to play a card from another zone (exiled to be played, a graveyard) encodes as the
            // plain `LAND` or `CAST` (`canon.rs`, `CAST`: "a cast permitted from another zone ... is not an
            // alternative cost").
            let elsewhere = o.source.is_some_and(|s| !game.state.zone(Zone::hand(me)).contains(&s) && !game.state.zone(Zone::BATTLEFIELD).contains(&s));
            // An ability another object grants a permanent ("enchanted land has ...") is one of the permanent's
            // own abilities by then (CR 113.10, 613.1f): its ordinal among them is its encoding, as gaussian's.
            // A cast from the hand that a permanent's static "without paying its mana cost" permission gives, on a card
            // with no alternative cost of its own, is that card's first alternative cost (CR 118.9, 601.2b): `CAST` with
            // `x = 1`, as gaussian's `FREE_HAND` (`canon_adapter_act.rs`, `cast_x`). Any other granted option keeps F6.
            let free_hand = k == act::CAST && o.index == 0 && !elsewhere && o.paid_by.as_ref().or(o.granted_by.as_ref()).is_some_and(|g| grants_free_hand_cast(game.cards.get(game.state.obj(g.object).card).text))
                && o.source.is_some_and(|s| game.cards.get(game.state.obj(s).card).ways.is_empty());
            let ability = if free_hand { 1 } else { ability };
            if !free_hand && (o.paid_by.is_some() || (o.granted_by.is_some() && !elsewhere && k != act::ACTIVATE)) {
                // F6: a permission or an alternative cost another object gives has no field in the record, so
                // the option would encode like the card's own cast and two options would read alike.
                if !unpayable(game, me, o) {
                    self.sess.exception(ExceptionClass::Unencodable, "option granted or paid by another object");
                }
                continue;
            }
            if o.source.is_some_and(|s| p.given_up.contains(&(turn, s))) {
                continue;
            }
            // This engine lists an ability whose `{T}` its tapped permanent cannot pay (CR 602.2b, 701.26a);
            // gaussian does not.
            if taps_itself(game, o) && o.source.is_some_and(|s| game.state.obj(s).tapped) {
                continue;
            }
            // Nor one whose cost takes more cards than there are (CR 118.3, 601.2h, 602.2b).
            if let Some(s) = o.source
                && let Some((need, count, another)) = match k {
                    act::ACTIVATE => cost_cards(game.cards.get(game.state.obj(s).card).text, ability),
                    act::CAST => cast_cost_cards(game.cards.get(game.state.obj(s).card).text),
                    _ => None,
                }
            {
                let zone = if matches!(need, CostCard::Hand | CostCard::HandCreature) { Zone::hand(me) } else { Zone::graveyard(me) };
                let fits = |c: &ObjectId| match need {
                    CostCard::Hand | CostCard::Graveyard => true,
                    CostCard::HandCreature | CostCard::GraveyardCreature => game.chars(*c).types.has(CardType::Creature),
                    CostCard::GraveyardInstantOrSorcery => {
                        let t = game.chars(*c).types;
                        t.has(CardType::Instant) || t.has(CardType::Sorcery)
                    }
                };
                if game.state.zone(zone).iter().filter(|c| fits(c) && !(another && **c == s)).count() < count {
                    continue;
                }
            }
            // Nor one printed under a striation its source has too few charge counters for (CR 702.184a, 721.2a).
            if k == act::ACTIVATE
                && let Some(s) = o.source
                && station_threshold(game.cards.get(game.state.obj(s).card).text, ability).is_some_and(|n| game.state.obj(s).counters(CounterKind::Charge) < i32::try_from(n).unwrap_or(i32::MAX))
            {
                continue;
            }
            // Nor one that costs more life than its player has (CR 119.4).
            if k == act::ACTIVATE
                && let Some(s) = o.source
                && cost_life(game.cards.get(game.state.obj(s).card).text, ability).is_some_and(|n| i64::from(game.state.player(me).life) < i64::from(n))
            {
                continue;
            }
            // Nor a play partner B marks `Unpayable` (it lists every play the rules let begin); `Unsure` ones are probed below.
            if k != act::PLAY_LAND && unpayable(game, me, o) {
                self.left_out(game, p, me, o, &OptRec { kind: k, ability, ..OptRec::default() });
                continue;
            }
            // A spell whose modes each cost something is listed where one of them can be paid (CR 702.172a).
            if k != act::PLAY_LAND && (!self.affordable(game, me, options, o) || self.payable_modes(game, me, options, o).is_some_and(|sets| sets.is_empty())) {
                self.left_out(game, p, me, o, &OptRec { kind: k, ability, ..OptRec::default() });
                self.note_short_cost(game, me, options, o, true);
                continue;
            }
            // Probe CAST/ACTIVATE on a copy: drop one partner B refuses or rolls back to priority (CR 601.2c, 602.2b, 118.3).
            let x_probe = if matches!(k, act::CAST | act::ACTIVATE) && announces_x(game, o) { self.payable_x(game, me, options, o) } else { XProbe::NoX };
            if matches!(x_probe, XProbe::NoneStand) {
                continue;
            }
            let cached_x = match x_probe {
                XProbe::Values(xs, checked) => Some((xs, checked)),
                _ => None,
            };
            let plain_ok = !matches!(k, act::CAST | act::ACTIVATE) || priority_accepted(game, me, o, false);
            // The kicked cast is its own option where the kicker can be paid too (`canon.rs`, flags bit 4).
            // Listed for a cast from a hand only, as gaussian lists it (`canon_kick.rs`).
            let kicked_ok = k == act::CAST
                && o.index == 0
                && o.source.is_some_and(|s| game.state.zone(Zone::hand(me)).contains(&s))
                && kicker_cost(game, me, o).zip(cost_of(game, o)).is_some_and(|(kc, cost)| {
                    if self.can_pay(game, me, options, o, &[&cost, &kc], 0, 0) == Some(true) {
                        priority_accepted(game, me, o, true)
                    } else {
                        self.left_out(game, p, me, o, &OptRec { kind: k, ability, kicked: true, ..OptRec::default() });
                        false
                    }
                });
            if !plain_ok && !kicked_ok {
                continue;
            }
            let source = self.r(o.source);
            let owner = o.source.and_then(|s| owner_of(game, s));
            let rec = OptRec { kind: k, source, ability, owner, ..OptRec::default() };
            // Two permissions for one card are one option: the record does not name the permission.
            if plain_ok && !(elsewhere && recs.contains(&rec)) {
                recs.push(rec);
                from.push(Some(o));
                from_x.push(cached_x.clone());
            }
            if kicked_ok {
                recs.push(OptRec { kind: k, source, ability, owner, kicked: true, ..OptRec::default() });
                from.push(Some(o));
                from_x.push(cached_x);
            }
        }
        // A priority decision posed is a sync point, as gaussian's (`canon_adapter.rs` `emit_sync`).
        if !recs.is_empty() && !elides(recs.len()) {
            self.sync_state(game, me.0);
        }
        let i = self.sess.decide(me.0, kind::PRIORITY, purpose(act::PASS, 0), &recs, &at).unwrap_or(0);
        let Some(o) = from[i] else { return Answer::Pass };
        self.base_stack = game.state.stack.len();
        self.kick_pending = recs[i].kicked;
        self.own_tap = taps_itself(game, o).then(|| self.r(o.source));
        self.sac_reserve = self.sac_reserve_of(game, me, o);
        self.own_sac = self.sac_reserve.self_ref;
        self.flex_ways = self.flex_ways(game, me, options, o);
        match recs[i].kind {
            act::PLAY_LAND => st.lands += 1,
            act::CAST => {
                st.casts += 1;
                p.paying = o.source;
                p.paying_act = act::CAST;
                self.note_short_cost(game, me, options, o, false);
            }
            k => {
                p.paying = o.source;
                p.paying_act = k;
            }
        }
        if self.sess.verbose
            && recs[i].kind != act::PLAY_LAND
            && let Some(s) = o.source
        {
            let play = Play { k: self.sess.k - 1, seat: me.0, act: recs[i].kind, source: recs[i].source, ..Play::default() };
            self.play = Some((play, s, Box::new(game.clone())));
        }
        self.mode_sets = self.payable_modes(game, me, options, o);
        (self.x_values, self.x_checked) = match from_x[i].take() {
            Some((xs, checked)) => (Some(xs), checked),
            None => (None, false),
        };
        let kicks = if self.x_values.is_none() { self.payable_kicks(game, me, options, o) } else { None };
        self.counts_kicks = kicks.is_some();
        self.x_values = self.x_values.take().or(kicks);
        let purpose = self.paying_purpose(game, p);
        // X is announced before the targets the action names (CR 601.2b, 601.2c), as gaussian poses it.
        if self.x_values.is_some() && !o.target_candidates.is_empty() {
            if let Some(Answer::Announce(x)) = self.announce_x(game, purpose, me) {
                self.x_announced = Some(x);
            }
        }
        let left = self.payable_targets(game, me, options, o);
        Answer::Act(self.filled(game, me, o, left, purpose, &at))
    }

    /// The candidate targets of cast `o` its cost can still be paid with, where a cost change reads the target
    /// ("costs {3} less if it targets a tapped creature"): a target that leaves the cost unpaid makes the cast
    /// illegal (CR 601.2c, 601.2f, 601.2h), so it is not offered. Every candidate otherwise, or when none pays.
    fn payable_targets(&mut self, game: &Game, me: PlayerId, options: &[ActionOption], o: &ActionOption) -> Vec<Target> {
        let all: Vec<Target> = o.target_candidates.iter().copied().collect();
        let Some(s) = o.source.filter(|_| o.kind == ActionKind::CastSpell && o.targets_required == 1) else { return all };
        let with = |t: &[Target]| cost_of(game, o).filter(|c| c.x == 0).map(|c| changed_with(game, me, o, s, c, t));
        let Some(plain) = with(&[]) else { return all };
        if all.iter().all(|t| with(&[*t]).is_some_and(|c| total_of(&c) == total_of(&plain))) {
            return all;
        }
        let have = i64::from(game.state.player(me).life);
        let kept: Vec<Target> =
            all.iter().copied().filter(|t| with(&[*t]).is_some_and(|c| self.can_pay(game, me, options, o, &[&c], 0, have) == Some(true))).collect();
        if kept.is_empty() { all } else { kept }
    }

/// An entry choice gaussian poses as two `MODE`s (0 yes, 1 no) where this engine asks a "may".
    fn two_modes(&mut self, game: &Game, me: PlayerId) -> Answer {
        let recs = [OptRec { mode: 0, ..OptRec::new(act::MODE) }, OptRec { mode: 1, ..OptRec::new(act::MODE) }];
        match self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game)) {
            Some(0) => Answer::Yes,
            _ => Answer::No,
        }
    }

    /// Whether `me` has the mana now for `cost`, a total that is no cast's and no activation's.
    pub(crate) fn total_payable(&mut self, game: &Game, me: PlayerId, cost: &ManaCost) -> bool {
        if cost.is_zero() {
            return true;
        }
        let options = self.payable_mana_options(game, me);
        let (srcs, opts) = self.pool_and_sources(game, me, &options);
        let (srcs, opts): (Vec<PaySource>, Vec<Option<&ActionOption>>) = srcs.into_iter().zip(opts).filter(|(_, q)| q.is_none_or(|q| pays_anything(game, q))).unzip();
        let (taps, sacs) = self.resource_costs(game, me, &srcs, &opts, None);
        let filters = self.unless_filters(game, me, &options);
        let have = i64::from(game.state.player(me).life);
        owed(cost, Some(0)).is_none_or(|(base, flex)| has_payable_plan_with_resources(&base, &flex, &srcs, &taps, &sacs, &SacReserve::default(), &filters, have))
    }

    /// The mana abilities that cost mana and may pay an unless cost.
    fn unless_filters(&mut self, game: &Game, me: PlayerId, options: &[ActionOption]) -> Vec<CostedSource> {
        let open: Vec<ActionOption> = options.iter().filter(|q| pays_anything(game, q)).cloned().collect();
        self.costed_sources(game, me, &open, None, true)
    }

    /// The plain sources that may pay an unless cost, with their options (`canon_map::unless_payers`): the engine's
    /// `remaining` is net of the pool it spends, and a mana ability that costs mana is one of `unless_filters`.
    fn unless_sources<'a>(&mut self, game: &Game, me: PlayerId, options: &'a [ActionOption]) -> (Vec<PaySource>, Vec<Option<&'a ActionOption>>) {
        let (srcs, opts) = self.pool_and_sources(game, me, options);
        let costed: Vec<bool> = opts.iter().map(|q| q.is_some_and(|q| is_costed(game, q))).collect();
        let pays: Vec<bool> = opts.iter().map(|q| q.is_none_or(|q| pays_anything(game, q))).collect();
        let keep = unless_payers(&srcs, &costed, &pays);
        srcs.into_iter().zip(opts).zip(keep).filter(|(_, k)| *k).map(|(p, _)| p).unzip()
    }

    /// Whether `me` can make the payment asked, `remaining` still owed, with what `options` offer.
    fn unless_payable(&mut self, game: &Game, me: PlayerId, remaining: &ManaCost, options: &[ActionOption]) -> bool {
        if find(options, ActionKind::PayCost).is_some() {
            return true;
        }
        self.follow(game);
        let (srcs, opts) = self.unless_sources(game, me, options);
        let (taps, sacs) = self.resource_costs(game, me, &srcs, &opts, None);
        let filters = self.unless_filters(game, me, options);
        let have = i64::from(game.state.player(me).life);
        owed(remaining, Some(0)).is_some_and(|(base, flex)| has_payable_plan_with_resources(&base, &flex, &srcs, &taps, &sacs, &SacReserve::default(), &filters, have))
    }

    /// The X of the payment `me` just chose to make (CR 107.3, 118.12), 0 where it has none. Partner B offers to raise X
    /// by one at a time; what each X owes is read off a copy of the game that raises it.
    fn payment_x(&mut self, game: &Game, me: PlayerId, options: &[ActionOption]) -> u32 {
        if find(options, ActionKind::IncreaseX).is_none() {
            return 0;
        }
        let mut copy = game.clone();
        let mut can = 0;
        while can <= MAX_X {
            let Some((id, RequestKind::UnlessPays { remaining, options, .. })) = copy.pending().filter(|r| r.player == me).map(|r| (r.id, r.kind.clone())) else { break };
            if !self.unless_payable(&copy, me, &remaining, &options) {
                break;
            }
            can += 1;
            let Some(o) = find(&options, ActionKind::IncreaseX) else { break };
            if copy.answer(id, me, Answer::Act(Action::of(o))).is_err() {
                break;
            }
        }
        decide_payment_x(&mut self.sess, me.0, |&x| x < can, MAX_X, &at(game))
    }

    /// One step of an unless-pays payment the seat chose to make: the engine's `PayCost` once the pool covers the
    /// cost, else the next source by the canonical rule (grain rule 2); declined when the rule finds none.
    fn unless_pay(&mut self, game: &Game, me: PlayerId, remaining: &ManaCost, options: &[ActionOption]) -> Answer {
        if self.raise_x > 0
            && let Some(o) = find(options, ActionKind::IncreaseX)
        {
            self.raise_x -= 1;
            return Answer::Act(Action::of(o));
        }
        if let Some(o) = find(options, ActionKind::PayCost) {
            self.unless_paying = None;
            return Answer::Act(Action::of(o));
        }
        self.follow(game);
        if let Some(a) = self.costed_step(game, me, options) {
            return a;
        }
        let (mut srcs, mut opts) = self.unless_sources(game, me, options);
        // A source that sacrifices a permanent only when no set without one pays (grain rule 2).
        let lean: Vec<bool> = opts.iter().map(|o| !o.is_some_and(|o| sacrifices(game, o))).collect();
        let (lean_srcs, lean_opts): (Vec<_>, Vec<_>) = srcs.iter().zip(&opts).zip(&lean).filter(|(_, k)| **k).map(|((s, o), _)| (*s, *o)).unzip();
        if self.resources_pay(game, me, remaining, &lean_srcs, &lean_opts, None, &SacReserve::default()) {
            let mut it = lean.iter();
            srcs.retain(|_| *it.next().unwrap_or(&true));
            let mut it = lean.iter();
            opts.retain(|_| *it.next().unwrap_or(&true));
        }
        let has_tapping = opts.iter().any(|q| q.is_some_and(|q| taps_other(game, q)));
        let has_sacing = opts.iter().any(|q| q.is_some_and(|q| sacs_other(game, q)));
        if has_sacing {
            let (taps, sacs) = self.resource_costs(game, me, &srcs, &opts, None);
            let plan = |s: &[PaySource]| split(game, me, remaining, Some(0), s)?.and_then(|(ow, _)| plan_payment(&ow, s));
            let keep: Vec<bool> = match plan_with_resources(&srcs, &taps, &sacs, &SacReserve::default(), &plan) {
                Some(steps) => (0..srcs.len()).map(|i| srcs[i].source == POOL_REF || steps.iter().any(|&(j, _)| j == i)).collect(),
                None => vec![false; srcs.len()],
            };
            let mut it = keep.iter();
            srcs.retain(|_| *it.next().unwrap_or(&true));
            let mut it = keep.iter();
            opts.retain(|_| *it.next().unwrap_or(&true));
        } else if (self.both_ways || srcs.iter().any(|s| s.source >= EXTRA_REF) || has_tapping)
            && let Some(keep) = self.plan_set(game, me, remaining, &srcs, &opts)
        {
            let mut it = keep.iter();
            srcs.retain(|_| *it.next().unwrap_or(&true));
            let mut it = keep.iter();
            opts.retain(|_| *it.next().unwrap_or(&true));
        }
        if let Some(Some((ow, _))) = split(game, me, remaining, Some(0), &srcs)
            && let Pick::Source(i, sym) = first_step(&ow, &srcs)
            && let Some(o) = opts[i]
        {
            self.wanted = sym;
            return Answer::Act(mana_action(o, sym));
        }
        let plan = |srcs: &[PaySource]| split(game, me, remaining, Some(0), srcs)?.and_then(|(ow, _)| plan_payment(&ow, srcs));
        let costed = self.unless_filters(game, me, options);
        if let Some(taps) = costed_plan(&costed, &srcs, &plan) {
            let sources: Vec<(u16, PaySource)> = permanents(&srcs).into_iter().zip(srcs.iter().copied()).collect();
            self.costed_run = Some(CostedRun { cost: remaining.clone(), taps, sources, costed, paying: None, sacrificing: true, purpose: None });
            if let Some(a) = self.costed_step(game, me, options) {
                return a;
            }
        }
        self.unless_paying = None;
        self.sess.exception(ExceptionClass::Error, "unless payment the rule cannot make");
        match find(options, ActionKind::DeclineCost) {
            Some(o) => Answer::Act(Action::of(o)),
            None => Answer::Cancel,
        }
    }

    fn pay(&mut self, game: &Game, p: &mut Policy, me: PlayerId, remaining: &ManaCost, options: &[ActionOption]) -> Answer {
        let turn = game.state.turn.number;
        if remaining.is_zero()
            && let Some(o) = find(options, ActionKind::ConfirmCasting)
        {
            return Answer::Act(Action::of(o));
        }
        self.follow(game);
        if let Some(a) = self.costed_step(game, me, options) {
            return a;
        }
        // An announced `{X}` is already in `generic`; the symbol stays in the engine's remaining cost.
        let (mut srcs, mut opts) = self.pool_and_sources_for(game, me, options, p.paying);
        // A source that costs mana is used only when the others do not pay (`canon_map::costed_plan`).
        let plain: Vec<bool> = opts.iter().map(|q| q.is_none_or(|q| !is_costed(game, q))).collect();
        let mut it = plain.iter();
        srcs.retain(|_| *it.next().unwrap_or(&true));
        let mut it = plain.iter();
        opts.retain(|_| *it.next().unwrap_or(&true));
        // A convoke, improvise or delve cast is paid in two phases (`canon_map::PayPhase`).
        let cast = p.paying.filter(|_| p.paying_act == act::CAST);
        let has_alt_pay = cast.is_some_and(|s| {
            let (c, i, d) = spell_pay_with(game, me, s);
            c || i || d
        });
        let lists_taps = options.iter().any(|o| matches!(o.kind, ActionKind::TapToPay | ActionKind::ExileToPay));
        let phase = PayPhase::of(
            has_alt_pay,
            lists_taps,
            options.iter().any(|o| mana_ability(game, o).is_some()),
            find(options, ActionKind::ConfirmCasting).is_some(),
        );
        if phase.counts_pool() && !options.iter().any(|o| o.kind == ActionKind::AssignMana) {
            for (i, &n) in game.state.player(me).pool.0.iter().enumerate() {
                for _ in 0..(n as usize) {
                    srcs.push(PaySource { source: POOL_REF, produces: bit(i), opt: false, creature: false });
                    opts.push(None);
                }
            }
            if self.used_for == p.paying {
                srcs.extend(floating(self.held.iter().copied()));
                opts.resize(srcs.len(), None);
            }
        }
        // The permanent whose ability is being paid taps for its own `{T}`, not for a tapping mana ability (CR 602.2b);
        // non-`{T}` mana abilities on the same permanent stay available.
        if self.own_tap.is_some() {
            let taps_self: Vec<bool> = srcs.iter().zip(&opts).map(|(s, &q)| source_taps_self(game, s, q)).collect();
            let keep = sources_without_own_tap(&srcs, &taps_self, self.own_tap);
            let mut it = keep.iter();
            srcs.retain(|_| *it.next().unwrap_or(&true));
            let mut it = keep.iter();
            opts.retain(|_| *it.next().unwrap_or(&true));
        }
        // Nor does a permanent sacrificed for the ability's own cost pay via a self-sacrificing mana ability (CR 601.2g-h).
        if let Some(own) = self.own_sac {
            let self_sac: Vec<bool> = opts.iter().map(|q| q.is_some_and(|q| mana_ability(game, q).is_some_and(|a| a.cost.sacrifices_self()))).collect();
            let mut keep = sources_without_double_sacrifice(&srcs, &self_sac, Some(own));
            let forages = |q: &ActionOption| mana_ability(game, q).zip(p.paying).is_some_and(|(a, active)| forages_only(game, me, a, active));
            keep.iter_mut().zip(&opts).for_each(|(k, q)| *k &= !q.is_some_and(forages));
            let mut it = keep.iter();
            srcs.retain(|_| *it.next().unwrap_or(&true));
            let mut it = keep.iter();
            opts.retain(|_| *it.next().unwrap_or(&true));
        }
        // Mana with a spending restriction pays only what the restriction allows (CR 106.6), as the
        // affordability test reads it; a static ability may let any type pay (CR 609.4b).
        let purpose = p.paying.map(|s| (if p.paying_act == act::CAST { ActionKind::CastSpell } else { ActionKind::ActivateAbility }, s)).filter(|_| p.paying_act != act::SPECIAL);
        let keep: Vec<bool> = opts.iter().map(|q| q.is_none_or(|q| restriction_admits(game, q, purpose))).collect();
        let for_costs = |(_, q): &(&PaySource, &Option<&ActionOption>)| q.is_some_and(|q| !restriction_admits(game, q, purpose) && !sacrifices(game, q) && pays_filters(game, q, options));
        let mut for_costs: Vec<PaySource> = srcs.iter().zip(&opts).filter(for_costs).map(|(s, _)| PaySource { produces: s.produces | FOR_COSTS, ..*s }).collect();
        // So does floating mana this payment has no use for, which partner B offers nothing for (CR 601.2g, 605.3a).
        if phase == PayPhase::Net {
            for_costs.extend(idle_floats(&floats(game, me), &srcs));
        }
        let mut it = keep.iter();
        srcs.retain(|_| *it.next().unwrap_or(&true));
        let mut it = keep.iter();
        opts.retain(|_| *it.next().unwrap_or(&true));
        // Only mana sources (pool and mana abilities), never convoke/improvise/delve, widen under CR 609.4b.
        if let Some(any) = spend_any(game, me, purpose) {
            for (s, q) in srcs.iter_mut().zip(&opts) {
                if !q.is_some_and(|q| matches!(q.kind, ActionKind::TapToPay | ActionKind::ExileToPay)) {
                    widen(std::slice::from_mut(s), Some(any));
                }
            }
        }
        // What the tap phase will list, planned for now so that the mana phase taps only its own share.
        if phase == PayPhase::Mana
            && let Some(c) = cast
        {
            let later = self.tap_sources(game, me, &ActionOption::on(ActionKind::CastSpell, c, 0));
            opts.resize(opts.len() + later.len(), None);
            srcs.extend(later);
        }
        // A source whose mana ability sacrifices it is a candidate only when no set without one pays (`canon.rs`, grain
        // rule 2): the plan without such taps when it pays, else with them in place of the same permanents' other
        // taps. A multi-mana source that does not sacrifice itself is an ordinary source.
        let multi: Vec<bool> = opts.iter().map(|o| o.is_some_and(|o| sacrifices(game, o))).collect();
        let lean: Vec<bool> = multi.iter().map(|m| !m).collect();
        let (lean_srcs, lean_opts): (Vec<_>, Vec<_>) = srcs.iter().zip(&opts).zip(&lean).filter(|(_, k)| **k).map(|((s, o), _)| (*s, *o)).unzip();
        // Decided once for a payment: what the sources that stay leave unpaid, the ones that go pay to the end.
        let sac_reserve = self.sac_reserve.clone();
        let lean_pays = self.sacrificing.is_none_or(|s| Some(s) != p.paying) && self.resources_pay(game, me, remaining, &lean_srcs, &lean_opts, self.own_tap, &sac_reserve);
        if !lean_pays {
            self.sacrificing = p.paying;
        }
        if self.used_for != p.paying {
            self.used.clear();
            self.both_ways = false;
            self.held.clear();
            self.used_for = p.paying;
        }
        let has_sacing = opts.iter().any(|q| q.is_some_and(|q| sacs_other(game, q))) || !sac_reserve.others.is_empty();
        let keep: Vec<bool> = if lean_pays {
            lean
        } else if !has_sacing && let Some(keep) = self.plan_set(game, me, remaining, &srcs, &opts) {
            // Of a permanent that can also pay without a sacrifice, the first printed way that pays (grain rule 2).
            keep
        } else {
            let with_multi: Vec<u16> = srcs.iter().zip(&multi).filter(|(_, m)| **m).map(|(s, _)| s.source).collect();
            srcs.iter().zip(&multi).map(|(s, m)| *m || !with_multi.contains(&s.source)).collect()
        };
        let mut it = keep.iter();
        srcs.retain(|_| *it.next().unwrap_or(&true));
        let mut it = keep.iter();
        opts.retain(|_| *it.next().unwrap_or(&true));
        // `canon_map::plan_payment` picks the optimal set over single-mana sources directly (no 14-permanent
        // limit); when multi-mana `EXTRA_REF` units or tap/sacrifice-other-permanents sources are present,
        // enforce single-use resource constraints (grain rule 2).
        let has_tapping = opts.iter().any(|q| q.is_some_and(|q| taps_other(game, q)));
        let has_sacing = opts.iter().any(|q| q.is_some_and(|q| sacs_other(game, q))) || !sac_reserve.others.is_empty();
        if has_sacing {
            let (taps, sacs) = self.resource_costs(game, me, &srcs, &opts, self.own_tap);
            let plan = |s: &[PaySource]| split(game, me, remaining, Some(0), s)?.and_then(|(ow, _)| plan_payment(&ow, s));
            let keep: Vec<bool> = match plan_with_resources(&srcs, &taps, &sacs, &sac_reserve, &plan) {
                Some(steps) => (0..srcs.len()).map(|i| srcs[i].source == POOL_REF || steps.iter().any(|&(j, _)| j == i)).collect(),
                None => vec![false; srcs.len()],
            };
            let mut it = keep.iter();
            srcs.retain(|_| *it.next().unwrap_or(&true));
            let mut it = keep.iter();
            opts.retain(|_| *it.next().unwrap_or(&true));
        } else if srcs.iter().any(|s| s.source >= EXTRA_REF || self.used.contains(&s.source)) || has_tapping {
            if let Some(keep) = self.plan_set(game, me, remaining, &srcs, &opts) {
                let mut it = keep.iter();
                srcs.retain(|_| *it.next().unwrap_or(&true));
                let mut it = keep.iter();
                opts.retain(|_| *it.next().unwrap_or(&true));
            } else if has_tapping {
                let (taps, sacs) = self.resource_costs(game, me, &srcs, &opts, self.own_tap);
                let plan = |s: &[PaySource]| split(game, me, remaining, Some(0), s)?.and_then(|(ow, _)| plan_payment(&ow, s));
                let keep: Vec<bool> = match plan_with_resources(&srcs, &taps, &sacs, &sac_reserve, &plan) {
                    Some(steps) => (0..srcs.len()).map(|i| srcs[i].source == POOL_REF || steps.iter().any(|&(j, _)| j == i)).collect(),
                    None => vec![false; srcs.len()],
                };
                let mut it = keep.iter();
                srcs.retain(|_| *it.next().unwrap_or(&true));
                let mut it = keep.iter();
                opts.retain(|_| *it.next().unwrap_or(&true));
            }
        }
        match split(game, me, remaining, Some(0), &srcs) {
            Some(Some((ow, _))) => {
                let actionable: Vec<bool> = opts.iter().map(Option::is_some).collect();
                let pains = pains(game, me, &srcs, &opts);
                match next_pay_decision(&ow, &srcs, &pains, &actionable) {
                    // Nothing listed is left to do: the mana phase ends, or the cost is paid (the pool, or Phyrexian
                    // life the split locked, CR 119.4).
                    PayDecision::Confirm => {
                        if let Some(o) = find(options, ActionKind::ConfirmCasting) {
                            return Answer::Act(Action::of(o));
                        }
                    }
                    PayDecision::Act(i, sym) => {
                        if let Some(o) = opts[i] {
                            let steps = pay_steps(&ow, &srcs, &pains).unwrap_or_default();
                            let waits = self.still_to_activate(game, &steps, &opts, o);
                            // The split of hybrid symbols is fixed before the first tap (CR 601.2f, 601.2h). Partner B
                            // takes floating mana off whatever it can pay, a hybrid symbol too, so a plan made again
                            // after each tap would split them another way: the rest of this one is kept.
                            if phase == PayPhase::Net
                                && (remaining.hybrid.iter().count() > 0 || remaining.twobrid.iter().any(|&n| n > 0))
                                && steps.iter().all(|&(i, _)| opts[i].is_some_and(|q| mana_ability(game, q).is_some()))
                            {
                                let refs = permanents(&srcs);
                                let mut taps: Vec<ManaTap> = Vec::new();
                                for &(i, sym) in &steps {
                                    if refs[i] != refs[steps[0].0] && taps.iter().all(|t| t.source != refs[i]) {
                                        taps.push(ManaTap { source: refs[i], sym, costed: false });
                                    }
                                }
                                self.costed_run = Some(CostedRun { cost: remaining.clone(), taps, sources: Vec::new(), costed: Vec::new(), paying: None, sacrificing: steps.iter().any(|&(i, _)| opts[i].is_some_and(|q| sacrifices(game, q))), purpose });
                            }
                            if mana_ability(game, o).is_some() {
                                if phase == PayPhase::Mana && o.restriction.is_some() {
                                    self.held.extend(srcs.iter().zip(&opts).filter(|(_, q)| q.is_some_and(|q| std::ptr::eq(q, o))).map(|(s, _)| s.produces));
                                }
                                let used = self.r(o.source);
                                self.used.push(used);
                            }
                            self.wanted = sym;
                            self.units_for = Some((remaining.clone(), others_than(&srcs, i)));
                            return Answer::Act(self.take_objects(game, me, o, &waits, mana_action(o, sym)));
                        }
                    }
                    PayDecision::Short => {}
                }
            }
            Some(None) => {
                let plan = |srcs: &[PaySource]| split(game, me, remaining, Some(0), srcs)?.and_then(|(ow, _)| plan_payment(&ow, srcs));
                // First without sources that sacrifice themselves, then with them (grain rule 2).
                let open: Vec<ActionOption> = options
                    .iter()
                    .filter(|q| self.own_sac.is_none_or(|r| q.source.and_then(|s| self.refs.get(s)) != Some(r) || !mana_ability(game, q).is_some_and(|a| a.cost.sacrifices_self())))
                    .cloned()
                    .collect();
                for (from, sacrificing) in [(&lean_srcs, false), (&srcs, true)] {
                    let costed = self.costed_sources(game, me, &open, purpose, sacrificing);
                    let from = &[from.as_slice(), &for_costs].concat();
                    let Some(mut taps) = costed_plan(&costed, from, &plan) else { continue };
                    let sources: Vec<(u16, PaySource)> = permanents(from).into_iter().zip(from.iter().copied()).collect();
                    // What the tap phase lists later is planned here and tapped there.
                    taps.retain(|t| t.costed || sources.iter().any(|s| s.0 == t.source && s.1.opt));
                    self.sacrificing = None;
                    self.costed_run = Some(CostedRun { cost: remaining.clone(), taps, sources, costed, paying: None, sacrificing, purpose });
                    if let Some(a) = self.costed_step(game, me, options) {
                        return a;
                    }
                }
            }
            None => self.sess.exception(ExceptionClass::Unencodable, "remaining cost outside the payment rule"),
        }
        // Only the extra mana of a tap pays (grain rule 2): planned again with it.
        if !self.count_taps && more_for_a_tap(game, me) {
            self.count_taps = true;
            let answer = self.pay(game, p, me, remaining, options);
            self.count_taps = false;
            return answer;
        }
        if let Some(s) = p.paying.take() {
            p.given_up.push((turn, s));
        }
        if let Some((play, ..)) = &mut self.play {
            play.no_plan = true;
        }
        match find(options, ActionKind::CancelCasting).or_else(|| find(options, ActionKind::ConfirmCasting)) {
            Some(o) => Answer::Act(Action::of(o)),
            None => Answer::Cancel,
        }
    }

    /// The keep-mask of gaussian's payment plan over `srcs` (CR 601.2g, 601.2h; `canon_map::best_units`). Pool units are
    /// always kept. `None` when nothing pays or the search would be too large.
    fn plan_set(&mut self, game: &Game, me: PlayerId, cost: &ManaCost, srcs: &[PaySource], opts: &[Option<&ActionOption>]) -> Option<Vec<bool>> {
        let pains = pains(game, me, srcs, opts);
        let mut perms: Vec<PayPermanent> = Vec::new();
        let mut keys: Vec<(u16, Option<(ActionKind, u32)>)> = Vec::new();
        // The permanents this payment has tapped that can still be sacrificed for more.
        let mut tapped: Vec<u16> = Vec::new();
        for (i, (s, o)) in srcs.iter().zip(opts).enumerate() {
            // The permanent or card by ref, also one no option lists yet; a pool unit is none.
            let o = o.filter(|o| o.kind != ActionKind::AssignMana);
            let source = match o.and_then(|o| o.source) {
                Some(q) => self.r(Some(q)),
                None if s.source != POOL_REF => s.source,
                None => continue,
            };
            let at = perms.iter().position(|p| p.source == source).unwrap_or_else(|| {
                perms.push(PayPermanent { source, creature: s.creature, used: self.used.contains(&source), ways: Vec::new() });
                perms.len() - 1
            });
            let key = (source, o.map(|o| (o.kind, o.index as u32)));
            let nth = keys.iter().filter(|k| k.0 == source).position(|k| *k == key);
            let way = match nth {
                Some(n) => &mut perms[at].ways[n],
                None => {
                    keys.push(key);
                    let ability = o.and_then(|o| mana_ability(game, o));
                    let tapping = ability.zip(o.and_then(|o| o.source)).and_then(|(a, q)| {
                        let pc = permanents_part!(&a.cost).filter(|_| !sacrifices_another(game, q, a))?;
                        let mut refs: Vec<u16> = payers(game, me, a, q, None).into_iter().map(|p| self.r(Some(p))).collect();
                        let n = (part_count!(&pc) as usize).max(1);
                        let acts = if a.cost.taps() { 1 } else { (refs.len() / n).max(1) };
                        refs.retain(|&r| Some(r) != self.own_tap);
                        refs.sort_unstable();
                        Some((refs, n, acts))
                    });
                    let taps = ability.is_none_or(|a| a.cost.taps());
                    if perms[at].used && !taps && ability.is_some_and(|a| a.cost.sacrifices_self()) {
                        tapped.push(source);
                    }
                    let pain = pains.get(i).copied().unwrap_or(0);
                    let order = (o.is_some_and(|o| sacrifices(game, o)), o.map_or(0, |o| o.index as u32));
                    perms[at].ways.push(PayWay { units: Vec::new(), pain, taps, tapping, order });
                    perms[at].ways.last_mut()?
                }
            };
            way.units.push(i);
        }
        for w in perms.iter_mut().flat_map(|p| &mut p.ways) {
            if let Some((_, _, each)) = &mut w.tapping {
                *each = (w.units.len() / (*each).max(1)).max(1);
            }
        }
        perms.sort_by_key(|p| p.source);
        in_order(&mut perms);
        let pool: Vec<usize> = (0..srcs.len()).filter(|&i| srcs[i].source == POOL_REF).collect();
        let pays = |units: &[usize]| {
            let sub: Vec<PaySource> = pool.iter().chain(units).map(|&i| srcs[i]).collect();
            matches!(split(game, me, cost, Some(0), &sub), Some(Some(_)))
        };
        let units = best_units_once(perms, &tapped, &mut self.both_ways, &pays)?;
        Some((0..srcs.len()).map(|i| pool.contains(&i) || units.contains(&i)).collect())
    }

    fn attackers(&mut self, game: &Game, me: PlayerId, eligible: &[ObjectId], players: &[PlayerId], walkers: &[ObjectId], must: &dyn Fn(ObjectId) -> bool, bars: &dyn Fn(ObjectId, Target) -> bool, unpaid: &dyn Fn(&Vec<(ObjectId, Target)>) -> bool, payable: &dyn Fn(&Vec<(ObjectId, Target)>) -> bool, st: &mut GameStats) -> Answer {
        self.follow(game);
        let at = at(game);
        let mut opps: Vec<PlayerId> = players.to_vec();
        opps.sort_by_key(|q| q.0);
        // Players, then their planeswalkers (CR 508.1b).
        let attacked: Vec<(Target, u16, Option<u8>)> = opps
            .iter()
            .map(|q| (Target::Player(*q), seat_ref(q.0), None))
            .chain(walkers.iter().map(|&w| (Target::Object(w), self.r(Some(w)), owner_of(game, w))))
            .collect();
        let mut order: Vec<(u16, ObjectId)> = eligible.iter().map(|&a| (self.r(Some(a)), a)).collect();
        order.sort_by_key(|&(r, a)| (r, a.0));
        let mut kept: Vec<(ObjectId, Target)> = Vec::new();
        for (r, a) in order {
            // An attacker whose declaration would leave a combat requirement unpaid is not offered: the
            // engine refuses such a declaration (this is the engine's own `unpaid` test), so posing it would
            // write a `D` record and then drop the declaration, and the trace would lie about the game.
            let mut defs: Vec<(u16, Option<u8>)> = Vec::new();
            for &(q, to, owner) in &attacked {
                if bars(a, q) {
                    continue;
                }
                let mut trial = kept.clone();
                trial.push((a, q));
                if unpaid(&trial) {
                    continue;
                }
                // CR 508.1d, 508.1h: an attack whose cost to attack the declaration so far could not pay is not offered,
                // as gaussian poses it (`canon_attackers.rs`, `can_afford`): declared, it would be cancelled at payment
                // and taken back (CR 508.1, 733), and asked again.
                if !payable(&trial) {
                    continue;
                }
                defs.push((to, owner));
            }
            let mut recs = attack_recs(r, owner_of(game, a), &defs);
            // A creature that attacks each combat if able is not offered `NO_ATTACK` (CR 508.1d), as gaussian
            // poses it; with no attack cost to weigh.
            if !defs.is_empty() && must(a) {
                recs.retain(|o| o.kind != act::NO_ATTACK);
            }
            let purpose = purpose_of(act::ATTACK, r, owner_of(game, a));
            let i = self.sess.decide(me.0, kind::ATTACK, purpose, &recs, &at).unwrap_or(0);
            if recs[i].kind == act::ATTACK {
                kept.extend(attacked.iter().find(|t| t.1 == recs[i].target).map(|t| (a, t.0)));
            }
        }
        st.attackers += kept.len() as u32;
        Answer::Attack(kept)
    }

    /// The block declaration as one pick list, as gaussian poses it: a `BLOCK` (blocker, attacker) for every pair
    /// the engine allows that is still open (each blocker up to its capacity; an attacker takes no more than its most), then
    /// `DONE` unless an attacker is blocked by fewer than its fewest (menace). Each pick is posed again from what is
    /// left until `DONE`, and the engine gets the whole declaration at once. Where blocks are required (CR 509.1c), only
    /// a pair that still lets the declaration obey the most requirements is listed, and `DONE` once it does, as gaussian
    /// lists them. `None` where a requirement meets a block cost, a group or a band, or the list cannot
    /// close: the caller answers natively.
    fn blockers(&mut self, game: &Game, me: PlayerId, allowed: &[(ObjectId, ObjectId)], requirements: &BlockRequirements) -> Option<Answer> {
        let q = requirements;
        if q.most > 0 && !(q.costs.is_empty() && q.groups.is_empty() && q.bands.is_empty()) {
            self.sess.exception(ExceptionClass::Unencodable, "block requirement owed");
            return None;
        }
        self.follow(game);
        let at = at(game);
        let limit = |a: ObjectId| requirements.limits.iter().find(|l| l.0 == a).map_or((1, u32::MAX), |l| (l.1, l.2));
        let capacities: Vec<(ObjectId, u32)> = q.capacities.iter().map(BlockCapEntry::block_cap).collect();
        let mut chosen: Vec<(ObjectId, ObjectId)> = Vec::new();
        loop {
            let on = |a: ObjectId, chosen: &[(ObjectId, ObjectId)]| chosen.iter().filter(|c| c.1 == a).count() as u32;
            let mut pairs = filter_block_pairs(allowed, &chosen, &requirements.limits, &capacities);
            if q.most > 0 {
                let mut tries = 20_000;
                let reaches = |p: &(ObjectId, ObjectId)| blocks_reach(allowed, &[&chosen[..], &[*p]].concat(), &q.limits, &capacities, &|b| q.obeyed(b), q.most, &mut tries);
                let Some(keep) = pairs.iter().map(reaches).collect::<Option<Vec<bool>>>() else {
                    self.sess.exception(ExceptionClass::Unencodable, "block requirement search");
                    return None;
                };
                let mut keep = keep.into_iter();
                pairs.retain(|_| keep.next().unwrap_or(false));
            }
            // A block whose cost the declaration could not pay is not offered (CR 509.1d, 509.1f): declared, it would be
            // taken back (CR 733) and asked again.
            if !q.costs.is_empty() {
                pairs.retain(|&p| self.total_payable(game, me, &q.total_cost(&[&chosen[..], &[p]].concat())));
            }
            let mut recs = Vec::with_capacity(pairs.len() + 1);
            for &(b, a) in &pairs {
                let blocker = self.r(Some(b));
                let attacker = self.r(Some(a));
                let owner = owner_of(game, b);
                recs.push(OptRec { kind: act::BLOCK, source: blocker, target: attacker, owner, ..OptRec::default() });
            }
            let closes = q.obeyed(&chosen) >= q.most && chosen.iter().all(|c| on(c.1, &chosen) >= limit(c.1).0);
            if closes {
                recs.push(OptRec::new(act::DONE));
            }
            if recs.is_empty() {
                self.sess.exception(ExceptionClass::Unencodable, "block list cannot close");
                return None;
            }
            let i = self.sess.decide(me.0, kind::BLOCK, 0, &recs, &at).unwrap_or(0);
            if recs[i].kind == act::DONE {
                return Some(Answer::Block(chosen));
            }
            chosen.push(pairs[i]);
        }
    }

    /// The purpose of a choice `source` asks: its cast's or activation's while that is being paid for, else 0
    /// (a choice made as a spell or ability resolves, grain rule 10).
    fn asked_purpose(&mut self, game: &Game, p: &Policy, source: ObjectId) -> u64 {
        if self.is_paying(game, p, source) { self.paying_purpose(game, p) } else { 0 }
    }

    /// Whether `source` is the object whose cast or activation is being made. A spell's object changes as it
    /// moves to the stack (CR 601.2a), so the two are compared by canonical ref as well as by id.
    fn is_paying(&mut self, game: &Game, p: &Policy, source: ObjectId) -> bool {
        let Some(s) = p.paying else { return false };
        if s == source {
            return true;
        }
        self.follow(game);
        let (a, b) = (self.refs.get(s), self.refs.get(source));
        a.is_some() && a == b
    }

    /// `canonical`'s answer, or the native one (counted) when it gives none.
    fn native_unless(
        &mut self,
        game: &Game,
        p: &mut Policy,
        request: &Request,
        st: &mut GameStats,
        canonical: impl FnOnce(&mut Self) -> Option<Answer>,
    ) -> Answer {
        match canonical(self) {
            Some(a) => a,
            None => {
                self.sess.native += 1;
                crate::decide(game, p, request, st)
            }
        }
    }

    /// Reads the payment being answered at the next question (verbose, #6122): what its last source added, and, where the
    /// question is no longer about it, its `M` record. One given up or taken back has none (the `T` record holds its steps).
    /// The purpose of the payment `request` asks about, `None` when it asks about none.
    fn payment_asked(&mut self, game: &Game, p: &Policy, request: &Request, taken_back: bool) -> Option<u64> {
        if !self.sess.verbose {
            return None;
        }
        let asked = match &request.kind {
            RequestKind::PayCosts { announcing: false, .. } => Some(self.paying_purpose(game, p)),
            RequestKind::UnlessPays { .. } => Some(0),
            _ => None,
        };
        if let Some(mut pay) = self.payment.take() {
            let pool = floats(game, PlayerId(pay.seat()));
            // A confirmation can end the mana phase only (`PayPhase`): the same cast is asked about again.
            let same = asked == Some(pay.purpose) && request.player.0 == pay.seat() && (!pay.confirmed || pay.purpose != 0);
            let over = pay.confirmed || matches!(request.kind, RequestKind::Priority { .. });
            if same || !over {
                // A question in between (the colour of a source, what it sacrifices) leaves the last source open.
                if same {
                    pay.settle(&pool);
                }
                self.payment = Some(pay);
            } else if !taken_back {
                pay.settle(&pool);
                self.payments = (pay.k(), if self.payments.0 == pay.k() { self.payments.1 + 1 } else { 1 });
                let line = pay.line(self.sess.game, self.payments.1 - 1, &pool);
                self.sess.side(&line);
            }
        }
        asked
    }

    /// Notes `answer` in the payment `request` asked about, whose purpose is `paying`; the first answer begins it.
    fn payment_answered(&mut self, game: &Game, request: &Request, paying: Option<u64>, answer: &Answer) {
        let Some(purpose) = paying else { return };
        let remaining: &ManaCost = match &request.kind {
            RequestKind::PayCosts { remaining, .. } => remaining,
            RequestKind::UnlessPays { remaining, .. } => remaining,
            _ => return,
        };
        let made = match answer {
            Answer::Act(a) => match a.kind {
                ActionKind::ActivateAbility => PaymentStepNote::Mana(self.r(a.source)),
                ActionKind::TapToPay => PaymentStepNote::Tap(self.r(a.source)),
                ActionKind::ExileToPay => PaymentStepNote::Exile(self.r(a.source)),
                ActionKind::ConfirmCasting | ActionKind::PayCost => PaymentStepNote::Confirm,
                ActionKind::CancelCasting | ActionKind::DeclineCost => PaymentStepNote::GiveUp,
                _ => PaymentStepNote::Other,
            },
            _ => PaymentStepNote::GiveUp,
        };
        // A payment that asks for nothing ("you may", put as a free payment) is none.
        if made == PaymentStepNote::GiveUp || (self.payment.is_none() && remaining.is_zero()) {
            self.payment = None;
            return;
        }
        let (k, seat) = (self.sess.k, request.player.0);
        let pay = self.payment.get_or_insert_with(|| {
            let owed = owed(remaining, Some(0));
            PaymentNote::new(k, seat, purpose, owed.as_ref().map(|(o, flex)| (o, flex.len())))
        });
        pay.step(made, &floats(game, request.player));
    }

    /// The canonical answer to `request`, noted in the play being made; at the next priority decision a play that was
    /// taken back is written as a `T` record (#6122).
    pub fn answer(&mut self, game: &Game, p: &mut Policy, request: &Request, st: &mut GameStats) -> Answer {
        let mut taken_back = false;
        if matches!(request.kind, RequestKind::Priority { .. })
            && let Some((play, source, before)) = self.play.take()
        {
            let (was, is) = (before.state.obj(source), game.state.obj(source));
            // A cast's card is where it was, still the same object; after an activation nothing has changed.
            let undone = if play.act == act::CAST { is.became.is_none() && is.zone == was.zone } else { !crate::canon_choose::state_mutated(&before, game) };
            if let Some(line) = play.taken_back(self.sess.game, undone) {
                taken_back = true;
                self.sess.side(&line);
            }
        }
        let first = self.play.is_none();
        let paying = self.payment_asked(game, p, request, taken_back);
        let answer = self.answer_to(game, p, request, st);
        self.payment_answered(game, request, paying, &answer);
        if !first && self.play.is_some() {
            let name = |s: String| s.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_string();
            let mut asked = name(format!("{:?}", request.kind));
            if let RequestKind::PayCosts { remaining, .. } = &request.kind {
                asked += &owed(remaining, None).map_or("?".into(), |(o, flex)| format!("{:?}+{}+{}+{}", o.colored, o.colorless, o.generic, flex.len()));
            }
            let said = match &answer {
                Answer::Act(a) => format!("{:?}:{}", a.kind, self.r(a.source)),
                other => format!("{other:?}"),
            };
            if let Some((play, ..)) = &mut self.play {
                play.step(&asked, &said);
            }
        }
        answer
    }

    /// The canonical answer to `request`; a request outside the canonical grain gets the native answer.
    fn answer_to(&mut self, game: &Game, p: &mut Policy, request: &Request, st: &mut GameStats) -> Answer {
        let me = request.player;
        self.mint_created(game);
        if !matches!(request.kind, RequestKind::May { .. } | RequestKind::ChooseReplacement { .. }) {
            self.pending_replace = None;
        }
        match &request.kind {
            RequestKind::ChooseTarget { .. } | RequestKind::ChooseModes { .. } if !self.early.is_empty() => self.early.pop_front().unwrap_or(Answer::Cancel),
            RequestKind::ChooseReplacement { sources, .. }
                if let Some(i) = PendingReplace::take_choose(&mut self.pending_replace, me.0, sources) =>
            {
                Answer::Index(i as u8)
            }
            RequestKind::May { source, .. }
                if let Some(yes) = PendingReplace::take_may(&mut self.pending_replace, me.0, *source) =>
            {
                if yes { Answer::Yes } else { Answer::No }
            }
            RequestKind::Priority { options } => {
                self.early.clear();
                self.unless_paying = None;
                self.raise_x = 0;
                self.pending_pick = None;
                self.copied.clear();
                self.energy_owed = None;
                self.taking = None;
                (self.costed_run, self.costed_last) = (None, None);
                self.units_for = None;
                self.sacrificing = None;
                self.both_ways = false;
                self.used.clear();
                self.held.clear();
                self.priority(game, p, me, options, st)
            }
            RequestKind::PayCosts { announcing: true, options, .. } if self.kick_pending => {
                self.kick_pending = false;
                match find(options, ActionKind::IncreaseX) {
                    Some(o) => Answer::Act(Action::of(o)),
                    None => {
                        self.sess.exception(ExceptionClass::Error, "kicked cast with no kicker announce");
                        crate::decide(game, p, request, st)
                    }
                }
            }
            RequestKind::PayCosts { announcing: true, .. } if self.x_values.is_some() || self.x_announced.is_some() => {
                let purpose = self.paying_purpose(game, p);
                self.native_unless(game, p, request, st, |c| c.announce_x(game, purpose, me))
            }
            RequestKind::PayCosts { announcing: false, remaining, options, .. } => {
                self.payment_begun = true;
                self.cast_targets = None;
                self.units_for = None;
                self.pay(game, p, me, remaining, options)
            }
            RequestKind::DeclareAttackers { eligible, players, planeswalkers, requirements, costs, .. } => {
                // What the engine says the declaration's total cost to attack comes to against the mana its player has
                // (`Game::attack_payment`; it asks a copy, the game does not change). One it can't judge is offered. A
                // declaration taken back after its cost went unpaid is asked again with no attack offered.
                let payable = |kept: &Vec<(ObjectId, Target)>| {
                    costs.is_empty()
                        || (!requirements.taken_back && game.clone().attack_payment(kept).is_none_or(|(_, paid)| paid != Some(false)))
                };
                self.attackers(
                    game,
                    me,
                    eligible,
                    players,
                    planeswalkers,
                    &|a| costs.is_empty() && requirements.required.iter().any(|r| r.attacker == a),
                    &|a, q| requirements.bars(a, q),
                    &|kept| requirements.unpaid(kept).is_some(),
                    &payable,
                    st,
                )
            }
            RequestKind::DeclareBlockers { allowed, requirements, .. } => match self.blockers(game, me, allowed, requirements) {
                Some(a) => a,
                None => {
                    self.sess.native += 1;
                    crate::decide(game, p, request, st)
                }
            },
            RequestKind::ChooseCards { source, .. }
                if let Some(card) = PendingPick::take_for(&mut self.pending_pick, me.0, *source) =>
            {
                Answer::Cards(vec![card])
            }
            RequestKind::ChooseCards { source, .. }
                if let Some(a) = self.taken_cards(game, me, *source, request) =>
            {
                a
            }
            RequestKind::ChooseCards { source, purpose: Purpose::PreventDamageFrom(left), cards, .. } => {
                let (by, left) = (*source, *left);
                self.shield_split(game, me, by, left, cards, request).unwrap_or_else(|| {
                    self.sess.exception(ExceptionClass::Unencodable, "shield split: damage unknown");
                    Answer::Cards(vec![cards[0]])
                })
            }
            RequestKind::ChooseCards { source, .. } if self.revealing.take() == Some(*source) => crate::decide(game, p, request, st),
            // Craft's materials (CR 702.167a): not posed, the fixed policy's answer, as before partner B asked them as a choice of cards.
            RequestKind::ChooseCards { purpose: Purpose::Craft, .. } => {
                self.sess.native += 1;
                crate::decide(game, p, request, st)
            }
            // Collect evidence (CR 701.59a), and a total of one colour's mana symbols: gaussian's pick
            // list of graveyard cards, `DONE` once their total reaches N (partner B's choice of cards with a goal of mana value or symbols).
            RequestKind::ChooseCards { rule, .. } if rule.goal.as_ref().is_some_and(|g| g.of == "mana value" || g.of.ends_with("mana symbols")) => {
                self.native_unless(game, p, request, st, |c| c.picks(game, me, 0, request))
            }
            // One permanent a player other than the resolving item's controller may sacrifice (CR 608.2d, 701.21a).
            RequestKind::ChooseCards { source, rule, purpose, .. }
                if matches!(rule.count, Count::UpTo(1)) && format!("{purpose:?}") == "Sacrifice" && anothers_item(game, me, *source) =>
            {
                self.anothers_sacrifice(game, me, request)
            }
            RequestKind::ChooseCards { source, .. } | RequestKind::SearchLibrary { source, .. } => {
                let purpose = self.asked_purpose(game, p, *source);
                self.native_unless(game, p, request, st, |c| c.picks(game, me, purpose, request))
            }
            RequestKind::DiscardToHandSize { .. } => self.native_unless(game, p, request, st, |c| c.picks(game, me, 0, request)),
            // A cost that removes counters from among permanents (CR 601.2h, 602.2b): gaussian's pick list of the permanents.
            RequestKind::RemoveCounters { pools, total, .. } => {
                let purpose = if p.paying.is_some() { self.paying_purpose(game, p) } else { 0 };
                self.follow(game);
                let held: Vec<((u16, Option<u8>), u32)> = pools.iter().map(|pl| ((self.r(Some(pl.object)), owner_of(game, pl.object)), pl.count)).collect();
                let taken = pick_counter_pools(&mut self.sess, me.0, purpose, &held, *total, &at(game));
                Answer::Counters(pools.iter().zip(taken).filter(|&(_, n)| n > 0).map(|(pl, n)| (pl.object, pl.kind, n)).collect())
            }
            // Harmonize's creature (CR 702.180a); crew and saddle are choices of cards with a goal of power, posed above.
            RequestKind::TapToReduce { source, .. } => {
                let purpose = self.asked_purpose(game, p, *source);
                self.native_unless(game, p, request, st, |c| c.picks(game, me, purpose, request))
            }
            RequestKind::DistributeCards { cards, destinations, source, may_shuffle } => {
                let purpose = self.asked_purpose(game, p, *source);
                // The text of what it is now: a land that entered as a copy has the copied land's.
                let any_order = game.cards.get(game.chars(*source).card).text.to_ascii_lowercase().contains("in any order");
                self.native_unless(game, p, request, st, |c| {
                    c.put_on_top(cards, destinations).or_else(|| c.arrange(game, me, cards, destinations)).or_else(|| c.looked(game, me, purpose, cards, destinations, *may_shuffle, any_order))
                })
            }
            RequestKind::ChooseSubtype { choices, .. } => {
                let names: Vec<String> = choices.iter().map(|t| format!("{t:?}")).collect();
                self.native_unless(game, p, request, st, |c| c.subtype(game, me, &names).map(|i| Answer::Subtype(choices[i])))
            }
            RequestKind::OrderTriggers { sources, abilities, .. } => self.order(game, p, request, sources, abilities, st),
            RequestKind::ChooseReplacement { sources, hints, subject, .. } => self.replacement(game, request, me, sources, hints, *subject),
            RequestKind::ChooseColors { choices, count, .. } if let Some(a) = self.planned_colors(game, me, *choices, *count) => a,
            RequestKind::ChooseColors { choices, count: 1, .. } => {
                let choices: Vec<Color> = choices.iter().collect();
                // A colour a triggered mana ability asks while a cast or activation is paid (CR 605.4a, 106.1b) takes the
                // purpose of what is paid for (grain rule 10); anywhere else it is 0.
                let purpose = if p.paying.is_some() && self.payment_begun { self.paying_purpose(game, p) } else { 0 };
                self.native_unless(game, p, request, st, |c| c.color(game, me, purpose, &choices))
            }
            // "Add two mana in any combination of colors" as something resolves (CR 106.1b, 608.2d): a colour for each, one
            // at a time, as gaussian asks it. In a payment the plan decides, no decision.
            RequestKind::ChooseColors { choices, count, purpose, .. }
                if *count > 1 && format!("{purpose:?}") == "AddMana" && !(p.paying.is_some() && self.payment_begun) =>
            {
                let choices: Vec<Color> = choices.iter().collect();
                self.native_unless(game, p, request, st, |c| {
                    let mut made = Vec::new();
                    for _ in 0..*count {
                        match c.color(game, me, 0, &choices)? {
                            Answer::Colors(one) => made.extend(one),
                            _ => return None,
                        }
                    }
                    Some(Answer::Colors(made))
                })
            }
            // The type of mana a payment's source adds (CR 106.7, 605.3b) is the plan's: the symbol it was tapped for, `{C}`
            // or the first for a generic one.
            RequestKind::ChooseModes { .. }
                if (p.paying.is_some() && self.payment_begun || self.unless_paying.is_some()) && type_asked(request).is_some() =>
            {
                let types = type_asked(request).unwrap_or_default();
                let of = |b: u8| types.iter().find(|t| t.1 == b);
                let pick = self.wanted.and_then(|c| of(bit(c))).or_else(|| of(COLORLESS)).unwrap_or(&types[0]);
                Answer::Modes(vec![pick.0])
            }
            // Which Phyrexian symbols are paid with 2 life (CR 107.4f), and which {2/c} with two generic mana (107.4e):
            // gaussian's split decides, no decision record.
            RequestKind::ChooseModes { modes, eligible, at_most, additional_cost: true, .. }
                if !modes.is_empty() && modes.iter().all(|m| matches!(m, Label::PayLife(_) | Label::PayGeneric(_))) =>
            {
                let page = eligible.len().min(self.flex_ways.len());
                let ways: Vec<bool> = self.flex_ways.drain(..page).collect();
                let mut chosen: Vec<u8> = eligible.iter().zip(&ways).filter(|(_, l)| **l).map(|(&i, _)| i).collect();
                chosen.truncate(usize::from(*at_most));
                Answer::Modes(chosen)
            }
            // "As an additional cost, pay {4} or sacrifice a creature" is part of the payment, no decision: the way that
            // is not mana, as gaussian's leader takes it (`canon_may.rs`).
            RequestKind::ChooseModes { additional_cost: true, source, eligible, .. }
                if !eligible.is_empty() && mana_or_another_cost(game.cards.get(game.state.obj(*source).card).text) =>
            {
                // Partner B lists the two ways in either order: the one that leaves less mana to pay is the other cost. It
                // also lists a behold there is nothing for, and takes the cast back once that is chosen (CR 701.4a).
                let can = payable_choices(game, me, *source);
                let open = eligible.iter().copied().filter(|m| can.is_empty() || can.iter().any(|c| c.0 == *m));
                Answer::Modes(open.min_by_key(|&m| (mana_asked(game, me, request, m), m)).into_iter().collect())
            }
            // A kicker that is no mana ("Kicker—Sacrifice a creature", CR 702.33a), bargain or casualty: not paid, or paid,
            // as chosen with the cast.
            RequestKind::ChooseModes { additional_cost: true, source, eligible, .. }
                if self.kick_pending && eligible.len() == 2 && game.cards.get(game.state.obj(*source).card).optional_cost.is_some() =>
            {
                self.kick_pending = false;
                Answer::Modes(vec![eligible[1]])
            }
            RequestKind::ChooseModes { additional_cost: true, source, eligible, .. }
                if game.cards.get(game.state.obj(*source).card).modal.is_none() && eligible.contains(&NO_EXTRA_MODE) =>
            {
                Answer::Modes(vec![NO_EXTRA_MODE])
            }
            // The choice of one of two piles another player separated (CR 700.3): gaussian's `CHOOSE` of `YES` (the pile
            // the separator made, partner B's first) and `NO` (the other), as its routine poses it.
            RequestKind::ChooseModes { modes, eligible, .. } if modes.len() == 2 && modes.iter().all(|m| matches!(m, Label::Pile { .. })) => {
                let first = modes.iter().position(|m| matches!(m, Label::Pile { first: true, .. })).unwrap_or(0) as u8;
                let recs = [OptRec::new(act::YES), OptRec::new(act::NO)];
                let yes = self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game)) == Some(0);
                let want = if yes { first } else { 1 - first };
                Answer::Modes(eligible.iter().copied().filter(|&m| m == want).take(1).collect())
            }
            RequestKind::ChooseModes { eligible, count, at_most, source, .. } => {
                // A modal trigger's modes (CR 700.2, bulleted list) are chosen as it is put on the stack
                // (grain rule 10: `ORDER` with its source); a non-modal "or" choice happens on resolution (0).
                self.follow(game);
                // What it is now: a permanent that entered as a copy has the copied card's abilities (CR 707.2).
                let card = game.cards.get(game.chars(*source).card);
                let is_modal = card.modal.is_some() || card.text.contains('\u{2022}');
                let paying = self.is_paying(game, p, *source);
                let text_lo = card.text.to_ascii_lowercase();
                // "If [condition], you may ... instead" (CR 608.2d): `YES` is the other outcome, partner B's first way.
                if !paying && !is_modal && *count == 1 && eligible.len() == 2 && may_instead(card.text) {
                    let yes = matches!(self.may(game, me, 0), Some(Answer::Yes));
                    return Answer::Modes(vec![eligible[usize::from(!yes)]]);
                }
                // Non-modal two-way "unless" resolution asks (CR 118.12: "discard two cards unless you discard...",
                // "sacrifice this unless you tap...", "loses 3 life unless they sacrifice..."): a single-object
                // choice by the controller is posed as one `PICK` / `DONE` list (CR 608.2d, 118.12); any other
                // stays `UNLESS` (`PAY` / `DECLINE`).
                if !paying && !is_modal && *count == 1 && eligible.len() == 2 && text_lo.contains("unless") {
                    let (m0, m1) = (eligible[0], eligible[1]);
                    // First of all: where both ways ask for the same cards (nothing in hand is of the kind), there is no choice.
                    if Self::same_outcome(game, request, Answer::Modes(vec![m0]), Answer::Modes(vec![m1])) {
                        return Answer::Modes(vec![m1]);
                    }
                    if let Some(ans) = self.collapse_optional_pick(
                        game,
                        request,
                        *source,
                        move || Answer::Modes(vec![m0]),
                        Answer::Modes(vec![m1]),
                    ) {
                        return ans;
                    }
                    let recs = [OptRec::new(act::PAY), OptRec::new(act::DECLINE)];
                    let pick = self.sess.decide(me.0, kind::UNLESS, 0, &recs, &at(game));
                    return match pick {
                        Some(0) => Answer::Modes(vec![m0]),
                        Some(_) => Answer::Modes(vec![m1]),
                        None => {
                            self.sess.native += 1;
                            crate::decide(game, p, request, st)
                        }
                    };
                }
                // "Unless they sacrifice a permanent or discard a card" (CR 118.12): whether to pay, then which way (in
                // printed order; partner B may list them the other way round), then the object.
                if !paying && !is_modal && *count == 1 && eligible.len() == 3 && text_lo.contains("unless") {
                    let mut ways = [eligible[0], eligible[1]];
                    ways.sort_by_key(|&m| unless_way_at(&text_lo, asked_verb(game, me, request, m).as_deref()));
                    let pays = [OptRec::new(act::PAY), OptRec::new(act::DECLINE)];
                    let modes = [0, 1].map(|mode| OptRec { mode, ..OptRec::new(act::MODE) });
                    let chosen = match self.sess.decide(me.0, kind::UNLESS, 0, &pays, &at(game)) {
                        Some(0) => self.sess.decide(me.0, kind::CHOOSE, 0, &modes, &at(game)).map(|i| ways[i]),
                        Some(_) => Some(eligible[2]),
                        None => None,
                    };
                    return match chosen {
                        Some(m) => Answer::Modes(vec![m]),
                        None => {
                            self.sess.native += 1;
                            crate::decide(game, p, request, st)
                        }
                    };
                }
                if !paying
                    && !is_modal
                    && *count == 1
                    && eligible.len() == 2
                    && !is_optional_or_cost(card.text)
                    && text_lo.contains("you may ")
                {
                    let (m0, m1) = (eligible[0], eligible[1]);
                    if let Some(ans) = self.collapse_optional_pick(
                        game,
                        request,
                        *source,
                        move || Answer::Modes(vec![m0]),
                        Answer::Modes(vec![m1]),
                    ) {
                        return ans;
                    }
                }
                if !paying
                    && !is_modal
                    && *count == 1
                    && (eligible.len() == 2 || eligible.len() == 3)
                    && is_optional_or_cost(card.text)
                {
                    let types = game.chars(*source).types;
                    let is_spell = types.has(CardType::Instant) || types.has(CardType::Sorcery);
                    let recs = optional_or_cost_recs(is_spell);
                    // gaussian asks for the two costs in printed order; partner B may list them the other way round.
                    let mut eligible: Vec<u8> = eligible.to_vec();
                    if eligible.len() == 3 {
                        let verb = |m: u8| asked_verb(game, me, request, m).map_or(usize::MAX, |v| text_lo.find(&format!("{v} ")).unwrap_or(usize::MAX));
                        eligible[..2].sort_by_key(|&m| verb(m));
                    }
                    if eligible.len() == 2 {
                        return match self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game)) {
                            Some(0) => Answer::Modes(vec![eligible[0]]),
                            Some(_) => Answer::Modes(vec![eligible[1]]),
                            None => {
                                self.sess.native += 1;
                                crate::decide(game, p, request, st)
                            }
                        };
                    }
                    return match self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game)) {
                        Some(0) => Answer::Modes(vec![eligible[0]]),
                        Some(_) => match self.sess.decide(me.0, kind::CHOOSE, 0, &recs, &at(game)) {
                            Some(0) => Answer::Modes(vec![eligible[1]]),
                            Some(_) => Answer::Modes(vec![eligible[2]]),
                            None => {
                                self.sess.native += 1;
                                crate::decide(game, p, request, st)
                            }
                        },
                        None => {
                            self.sess.native += 1;
                            crate::decide(game, p, request, st)
                        }
                    };
                }
                let purpose = if paying {
                    self.paying_purpose(game, p)
                } else if is_modal {
                    let in_stack = game.state.zone(Zone::STACK).contains(source);
                    let types = game.chars(*source).types;
                    let is_spell = types.has(CardType::Instant) || types.has(CardType::Sorcery);
                    purpose_of(modal_purpose_act(in_stack, is_spell), self.r(Some(*source)), owner_of(game, *source))
                } else {
                    0
                };
                if !paying {
                    self.mode_sets = None;
                }
                let eligible: Vec<u32> = eligible.iter().map(|&m| m as u32).collect();
                let paws = pawprint_modes(card.text);
                self.native_unless(game, p, request, st, |c| c.modes(game, me, purpose, &eligible, *count as usize, *at_most as usize, paws))
            }
            RequestKind::UnlessPays { options, question, remaining, source, .. } => {
                self.yields.clear();
                if self.unless_paying == Some(*source) {
                    return self.unless_pay(game, me, remaining, options);
                }
                let second = self.second_way.take().filter(|w| w.0 == *source).map(|w| w.1);
                if !self.is_paying(game, p, *source)
                    && remaining.is_zero()
                    && let Some(pay_opt) = find(options, ActionKind::PayCost)
                    && let Some(dec_opt) = find(options, ActionKind::DeclineCost)
                    && let Some(ans) = self.collapse_optional_pick(
                        game,
                        request,
                        *source,
                        || Answer::Act(Action::of(pay_opt)),
                        Answer::Act(Action::of(dec_opt)),
                    )
                {
                    return ans;
                }
                // This engine asks a "you may pay ... to" (a payment for an effect) through the same request as an
                // "unless" (a payment or a loss); only the latter, worded "pay ..., or ...", is gaussian's
                // `UNLESS` (CR 118.12), the former its ordinary `YES` / `NO` choose (`canon.rs`).
                // Extort (CR 702.101a) asks a bare "pay {cost}?" for an effect.
                let may = match declining_costs(question.ask, question.detail) {
                    Some(costs) => !costs,
                    None => {
                        pays_for_an_effect(question.ask)
                            || question.verb == "Extort"
                            || (remaining.is_zero() && may_then(game.cards.get(game.state.obj(*source).card).text))
                    }
                };
                // gaussian asks a payment only when it can be paid now (CR 118.12; `exec/pay.rs` step 1): otherwise
                // the decline is the one answer.
                if !self.unless_payable(game, me, remaining, options) {
                    self.sess.elided += 1;
                    return match find(options, ActionKind::DeclineCost) {
                        Some(o) => Answer::Act(Action::of(o)),
                        None => crate::decide(game, p, request, st),
                    };
                }
                let paid = match second {
                    Some(pays) => Some(pays),
                    None if !may && asks_second_way(game, request, *source, options) => self.unless(game, me, options, may).and_then(|pays| {
                        // One payment, two ways ("pays {1} or 1 life"): whether to pay, then which way (`canon.rs`).
                        let modes = [0, 1].map(|mode| OptRec { mode, ..OptRec::new(act::MODE) });
                        let first = pays && self.sess.decide(me.0, kind::CHOOSE, 0, &modes, &at(game))? == 0;
                        self.second_way = (!first).then_some((*source, pays));
                        Some(first)
                    }),
                    None => self.unless(game, me, options, may),
                };
                match paid {
                    Some(true) => {
                        self.unless_paying = Some(*source);
                        self.both_ways = false;
                        self.raise_x = self.payment_x(game, me, options);
                        self.unless_pay(game, me, remaining, options)
                    }
                    Some(false) => match find(options, ActionKind::DeclineCost) {
                        Some(o) => Answer::Act(Action::of(o)),
                        None => crate::decide(game, p, request, st),
                    },
                    None => {
                        self.sess.native += 1;
                        crate::decide(game, p, request, st)
                    }
                }
            }
            RequestKind::AssignCombatDamage { divisions } => {
                self.native_unless(game, p, request, st, |c| c.combat_damage(game, me, divisions))
            }
            // Fabricate (CR 702.123a: counters or Servos) is gaussian's two-option `MODE` (0 counters, 1 Servos);
            // this engine asks it as a "may" whose yes is the counters. Another "may put counters" stays YES / NO.
            RequestKind::May { purpose: Purpose::PutCounters(..), source, .. }
                if game.cards.get(game.state.obj(*source).card).text.contains("Fabricate") =>
            {
                self.two_modes(game, me)
            }
            // A gift (CR 702.174a) is gaussian's choice of the opponent to promise it to, or `DECLINE`, as the
            // spell is cast; this engine asks it as a "may".
            RequestKind::May { purpose: Purpose::PromiseGift(..), .. } if game.state.players.len() == 2 => {
                // A promise whose spell then has no legal target takes the cast back: gaussian does not ask (CR 601.2c,
                // 702.174m).
                if takes_back(game, request, Answer::Yes) {
                    return Answer::No;
                }
                self.follow(game);
                let purpose = self.paying_purpose(game, p);
                match self.target_rec(game, &Target::Player(PlayerId(1 - me.0))) {
                    Some(t) => match self.sess.decide(me.0, kind::CHOOSE, purpose, &[t, OptRec::new(act::DECLINE)], &at(game)) {
                        Some(0) => Answer::Yes,
                        _ => Answer::No,
                    },
                    None => {
                        self.sess.native += 1;
                        crate::decide(game, p, request, st)
                    }
                }
            }
            // Unleash (CR 702.98a) is gaussian's entry choice: `MODE` 0 the counter, 1 none.
            RequestKind::May { purpose: Purpose::Ask(q), .. } if q.verb == "Unleash" => self.two_modes(game, me),
            // "Its owner puts it on their choice of the top or bottom of their library" (CR 401.4, 608.2d) is no "you may":
            // gaussian's two options in printed order, `MODE` 0 the top, 1 the bottom.
            RequestKind::May { purpose: Purpose::Ask(q), .. } if q.verb == "PutOnTop" && (q.yes, q.no) == ("Top", "Bottom") && !q.ask.contains(" and ") => self.two_modes(game, me),
            RequestKind::May { purpose: Purpose::Ask(q), source } if q.verb == "CopyAsEnters" => {
                self.native_unless(game, p, request, st, |c| c.enter_as_copy(game, request, *source).or_else(|| c.may(game, me, 0)))
            }
            RequestKind::May { purpose: Purpose::Ask(q), .. } if q.verb == "PayEnergy" && q.no == "Pay no more" => {
                self.native_unless(game, p, request, st, |c| c.energy(game, me))
            }
            // "You may discard a card. If you don't, you lose 5 life": declining has a consequence, so it is an `UNLESS`.
            RequestKind::May { purpose: Purpose::Ask(q), .. } if q.ask.contains(" instead of losing ") => {
                let recs = [OptRec::new(act::PAY), OptRec::new(act::DECLINE)];
                match self.sess.decide(me.0, kind::UNLESS, 0, &recs, &at(game)) {
                    Some(0) => Answer::Yes,
                    _ => Answer::No,
                }
            }
            // An offer to put targets back into the library, made when none was chosen: there is nothing to do, and
            // gaussian does not ask (CR 608.2d).
            RequestKind::May { purpose: Purpose::Ask(q), .. } if q.verb == "ShuffleIntoLibrary" && !yes_empties_graveyard(game, me, request) => Answer::No,
            // Endure (CR 701.63a): the permanent's controller puts the counters on it or does not, and then gets the token:
            // `YES` (the counters) or `NO`, as gaussian and partner B both ask it. No pick list: nothing is picked.
            RequestKind::May { purpose: Purpose::Ask(q), .. } if is_endure(q.verb, q.ask) => {
                if decide_endure(&mut self.sess, me.0, &at(game)) { Answer::Yes } else { Answer::No }
            }
            // "You may reveal it" of a card looked at, where it is not one that may be: partner B asks either way, gaussian
            // only when there is something to reveal (CR 608.2d).
            RequestKind::May { purpose: Purpose::Ask(q), .. } if q.verb == "RevealChosenTypeToHand" && !yes_fills_hand(game, me, request) => Answer::No,
            // A land that may reveal a card of its types as it enters (CR 614.1c): gaussian's entry choice,
            // `MODE` 0 reveal, 1 enter tapped, asked only when the hand holds such a card.
            RequestKind::May { purpose: Purpose::Optional, source, .. }
                if let Some(types) = reveal_types(game.cards.get(game.state.obj(*source).card).text) =>
            {
                let held = game.state.zone(Zone::hand(me)).iter().any(|&c| {
                    c != *source && {
                        let sub = format!("{:?}", game.cards.get(game.state.obj(c).card).subtypes);
                        sub.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|w| types.contains(&w))
                    }
                });
                if !held {
                    return Answer::No;
                }
                let a = self.two_modes(game, me);
                self.revealing = matches!(a, Answer::Yes).then_some(*source);
                a
            }
            // Madness (CR 702.35a-b, 601.2f-h, 608.2g): gaussian poses YES / NO only when the madness cost
            // has a payable plan; partner B asks unconditionally, so an unpayable madness cost is declined
            // inside the glue without surfacing a decision.
            RequestKind::May { purpose: Purpose::CastForMadness, source, .. } => {
                let payable = self.madness_affordable(game, me, *source);
                let purpose = self.asked_purpose(game, p, *source);
                if decide_madness_may(&mut self.sess, me.0, purpose, payable, &at(game)) {
                    Answer::Yes
                } else {
                    Answer::No
                }
            }
            // A free cast whose additional cost can't be paid is none: partner B asks either way (CR 601.2h, 608.2d).
            RequestKind::May { purpose: Purpose::CastFree | Purpose::CastFoundOrHand, source }
                if !free_cast_pays(game, p, request, *source, &mut self.tried) =>
            {
                self.sess.elided += 1;
                Answer::No
            }
            // "Look at the top card of your library. If it's a land card, you may put it onto the battlefield" (CR 701.20a,
            // 608.2d): the subject is the land on top, so gaussian's pick list of it and `DONE`, not `YES` / `NO`.
            RequestKind::May { purpose: Purpose::Optional, source } if let Some(land) = looked_land(game, me, *source) => {
                self.may_object(game, me, land)
            }
            // The same text with no land on top (or an empty library): the condition is false, so there is nothing to
            // choose (CR 608.2c, 701.20a); partner B asks the "may" before it reads the condition, gaussian does not ask.
            RequestKind::May { purpose: Purpose::Optional, source } if looks_to_battlefield(game, *source) => Answer::No,
            // "Exile the top card ... you may cast it" (CR 601.2, 608.2d): partner B asks with the exiled card itself as the
            // source, the one object the cast would move, so gaussian's pick list of it and `DONE`. Glue not compiled by the seat.
            RequestKind::May { purpose: Purpose::CastFree, source }
                if game.state.zone(Zone::exile(game.state.obj(*source).owner)).contains(source) =>
            {
                self.may_object(game, me, *source)
            }
            // The same with a cost to pay, and "you may play it" of an exiled land (CR 305.1, 608.2d, #6601).
            RequestKind::May { purpose: Purpose::Cast, source } if in_exile(game, *source) => self.may_object(game, me, *source),
            RequestKind::May { purpose: Purpose::Ask(q), source } if q.verb == "PlayLandDuringResolution" && in_exile(game, *source) => {
                self.may_object(game, me, *source)
            }
            // "Exile the top card of a library. You may cast it" (CR 601.2, 608.2d): partner B asks `Purpose::Cast` with the
            // ability's source (the permanent, not the card) and the exiled card is the newest object in either exile zone.
            RequestKind::May { purpose: Purpose::Cast, source } if let Some(card) = exiled_to_cast(game, me, *source) => {
                self.may_object(game, me, card)
            }
            RequestKind::May { source, .. } => {
                if !self.is_paying(game, p, *source)
                    && let Some(ans) = self.optional_draw_replace(game, request, me, *source)
                {
                    return ans;
                }
                if !self.is_paying(game, p, *source)
                    && let Some(ans) = self.collapse_optional_pick(game, request, *source, || Answer::Yes, Answer::No)
                {
                    return ans;
                }
                let purpose = self.asked_purpose(game, p, *source);
                // "You may pay; if you do, A; otherwise, B": declining has a consequence, so it is an `UNLESS`.
                if purpose == 0 && declining_does_something(game.cards.get(game.state.obj(*source).card).text) {
                    let recs = [OptRec::new(act::PAY), OptRec::new(act::DECLINE)];
                    let paid = self.sess.decide(me.0, kind::UNLESS, 0, &recs, &at(game)) == Some(0);
                    return if paid { Answer::Yes } else { Answer::No };
                }
                self.native_unless(game, p, request, st, |c| c.may(game, me, purpose))
            }
            RequestKind::ChooseTarget { purpose: Purpose::CopyWhich, source, .. }
                if let Some(which) = PendingPick::take_for(&mut self.pending_pick, me.0, *source) =>
            {
                Answer::Targets([Target::Object(which)].into_iter().collect())
            }
            RequestKind::ChooseTarget { candidates, replacing: Some(was), .. } if was.copy.is_some() => {
                self.native_unless(game, p, request, st, |c| c.new_target(game, me, candidates, was))
            }
            RequestKind::ChooseNumber { least, most, .. } => {
                self.native_unless(game, p, request, st, |c| c.number(game, me, *least, *most).map(Answer::Announce))
            }
            RequestKind::ChooseTarget { candidates, least, count, optional, together, source, purpose: why, .. } if together.is_none() => {
                // A cast with `{X}` announces X before its targets (CR 601.2b, 601.2c), as gaussian poses it.
                if self.x_values.is_some() && self.x_announced.is_none() && self.is_paying(game, p, *source) {
                    let purpose = self.paying_purpose(game, p);
                    if let Some(Answer::Announce(x)) = self.announce_x(game, purpose, me) {
                        self.x_announced = Some(x);
                    }
                }
                // Grain rule 10: an ability's targets asked outside its source's own cast or activation are a
                // triggered ability's, put on the stack: `ORDER` with the trigger's source. Proliferate
                // (CR 701.27a) is a non-targeting resolution choice (`PICK` / `DONE`, purpose 0) that this
                // engine asks through `ChooseTarget`.
                // The source may be a card that has just changed zones (an enters trigger): follow first.
                self.follow(game);
                let paying = p.paying_act != act::SPECIAL && self.is_paying(game, p, *source);
                let proliferate = !paying
                    && *optional
                    && matches!(why, Purpose::Targets)
                    && game.cards.get(game.state.obj(*source).card).text.to_ascii_lowercase().contains("proliferate");
                let purpose = if proliferate {
                    0
                } else if matches!(why, Purpose::Targets) {
                    self.target_purpose(game, p, *source)
                } else {
                    self.paying_purpose(game, p)
                };
                // Drop illegal spell targets (the spell itself, CR 115.5; earlier targets for "other target",
                // CR 115.3, 601.2c) before counting candidates so an optional slot with none left is elided.
                let left = self.filter_cast_candidates(game, purpose, Some(*source), candidates.iter().copied().collect());
                // `least` is the minimum and `count` the maximum, so a variable count can decline the rest.
                let n = (*count as usize).min(left.len());
                let least = if *optional { 0 } else { (*least as usize).min(n) };
                // A trigger whose later target has no candidate leaves the stack (CR 603.3d): no target is asked.
                if !paying && n == 1 && OptRec::decode(purpose).kind == act::ORDER && drops_trigger(game, request, left[0]) {
                    return Answer::Targets(left.into_iter().take(1).collect());
                }
                match self.pick_targets(game, me, purpose, left, least, n, proliferate, &at(game)) {
                    Some(t) => {
                        self.record_cast_targets(purpose, &t);
                        Answer::Targets(t.into_iter().collect())
                    }
                    None => {
                        self.sess.native += 1;
                        crate::decide(game, p, request, st)
                    }
                }
            }
            RequestKind::ChooseDividedTargets { source, candidates, total, max_targets, optional, .. } => {
                self.follow(game);
                let purpose = self.target_purpose(game, p, *source);
                let left = self.filter_cast_candidates(game, purpose, Some(*source), candidates.iter().copied().collect());
                // "Any number of targets" has no maximum: partner B gives 0.
                let most = if *max_targets == 0 { left.len() } else { *max_targets as usize };
                let most = most.min(*total as usize).min(left.len());
                let least = usize::from(!*optional).min(most);
                let at = at(game);
                match self.pick_targets(game, me, purpose, left, least, most, false, &at) {
                    Some(t) => {
                        self.record_cast_targets(purpose, &t);
                        self.divided(game, me, purpose, &t, *total, &at)
                    }
                    None => {
                        self.sess.native += 1;
                        crate::decide(game, p, request, st)
                    }
                }
            }
            _ => {
                self.sess.native += 1;
                crate::decide(game, p, request, st)
            }
        }
    }
}

/// Deck lists by file name, for the start lines' `deck` fields.
pub fn lists_by_name(files: &[PathBuf]) -> Result<HashMap<String, Vec<String>>, String> {
    let mut m = HashMap::new();
    for f in files {
        let name = f.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        m.insert(name, crate::read_list(f)?);
    }
    Ok(m)
}

/// The start file's lines, one deal each.
pub fn read_start(path: &Path, games: Option<u64>) -> Result<Vec<Deal>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut deals = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        deals.push(crate::canon_map::parse_start(line)?);
    }
    deals.truncate(games.map_or(usize::MAX, |g| g as usize));
    if deals.is_empty() {
        return Err(format!("{}: no start lines", path.display()));
    }
    Ok(deals)
}

/// Seats a deal's two decks in start order, refusing what this two-seat driver cannot deal.
pub fn seat_start(deal: &Deal, lists: &HashMap<String, Vec<String>>) -> Result<Vec<Vec<String>>, String> {
    if deal.seats.len() != 2 {
        return Err(format!("start game {}: {} seats; this driver seats two", deal.game, deal.seats.len()));
    }
    let mut seated = Vec::new();
    for s in &deal.seats {
        if !s.commanders.is_empty() {
            return Err(format!("start game {}: commanders are not dealt by this driver (ASSUMPTION A3, README)", deal.game));
        }
        let name = Path::new(&s.deck).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let list = lists.get(&name).ok_or(format!("start game {}: no deck list {name} under --decks", deal.game))?;
        let names = crate::canon_map::names_in_order(s, list)?;
        if let Some(bad) = names.iter().find(|n| crate::refusal(n).is_some()) {
            return Err(format!("a deck holds a card the engine refuses: {bad}"));
        }
        seated.push(names);
    }
    Ok(seated)
}

/// Whether gaussian leaves these replacement effects unasked (CR 616.1; `gx-core::replace::alike`, `canon.rs` "Replacement
/// order"): regeneration shields all of the event's permanent (CR 701.19a), or one printed ability several times over -
/// one hint, of objects of one card under one controller, an ability that asks nothing and spends nothing of its source
/// (`repl_stateless`: no "you may", no damage, no rider but tokens added or made on exile): gaussian's effects that spend
/// nothing of their source. Partner B has already made one option of each set it finds identical, and asks none of prevent-all ones.
pub(crate) fn alike(game: &Game, sources: &[ObjectId], hints: &[std::borrow::Cow<'static, str>], subject: Option<ObjectId>) -> bool {
    let card = |s: ObjectId| game.state.obj(s).card;
    let shield = |s: ObjectId| {
        game.cards.get(card(s)).replacements.is_empty()
            && game.state.effects.iter().any(|e| e.source == s && Some(e.affected) == subject && matches!(e.kind, EffectKind::RegenerationShield))
    };
    if sources.iter().all(|&s| shield(s)) {
        return true;
    }
    let one = sources.windows(2).all(|w| card(w[0]) == card(w[1]) && game.state.obj(w[0]).controller == game.state.obj(w[1]).controller)
        && hints.windows(2).all(|w| w[0] == w[1]);
    one && sources.first().zip(hints.first()).is_some_and(|(&s, h)| plain_effect(game, s, h.as_ref()))
}

/// Whether `s` has the replacement effect that `hint` names, and it asks nothing and spends nothing of its source
/// ([`repl_stateless`]).
pub(crate) fn plain_effect(game: &Game, s: ObjectId, hint: &str) -> bool {
    game.cards.get(game.state.obj(s).card).replacements.iter().any(|r| {
        r.hint == hint
            && repl_stateless(&ReplShape {
                hint: r.hint,
                text: game.cards.get(game.state.obj(s).card).text,
                zone_change: matches!(r.kind, ReplacementKind::ZoneChange),
                optional: r.optional.is_some(),
                then: r.then.is_some(),
                // Gone from partner B (folded into `then`, which reads as it did).
                afterward: false,
                damage: r.damage.is_some(),
                plus: r.plus.is_some(),
            })
    })
}
