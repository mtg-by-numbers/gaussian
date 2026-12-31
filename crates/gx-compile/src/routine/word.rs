//! `gx-compile::routine::word`: a target word read as a whole, gathered into a
//! set register (CR 115.1, 601.2c, 608.2b).
//!
//! The body of a spell with a word of many targets ("destroy eight target
//! artifacts") reads the word as the `ObjSet::Union` of its targets, which the
//! routine compiles into one arm per target, each naming its target register.
//! A word of seven or eight targets leaves the body no register for anything
//! else (`compile:registers`), so such a body is compiled a second time with the
//! word as a set:
//!
//! | Routine | Op text |
//! |---|---|
//! | top | `SET_OP sK, sK, #0`, then `SET_ADD sK, r<i>, #0` for each target `i` of the word (a dead register adds nothing, CR 608.2b) |
//! | effect on the word (`Destroy`, `DestroyNoRegen`, `Tap`, `Untap`, `Move`, `AddCounters`, `Counter`, `PutAttached`, `CreateTokenCopiesEach`, a `Library::Put` onto the battlefield, `CountersWhole` or `ForEachObject` of a run word, also inside an `If` branch) | `BATCH_OPEN`; `FOR_EACH_IN r<first>, sK, #end`; the effect on `Target(first)`; `NEXT`; `BATCH_CLOSE` (CR 608.2f: one batch) |
//!
//! Three more reads of a word, for the exile bodies that name the cards they moved:
//!
//! | Effect | Op text |
//! |---|---|
//! | `Move(word, Exile)` a later return reads (`until::exile`, `m1p_delayed`) | for a next-end-step return, one `MOVE_SET` to exile and one held `DELAY` for the whole set (CR 603.7c, 608.2f); for an "until" return, `FOR_EACH_IN` with `EXILE`, `LINK` and `DELAY` (CR 610.3) |
//! | any other `Move(word, d)` a later instruction reads as the cards moved | `MOVE_SET sK, #zone, #cause` on the word's own set, recorded for the read (CR 608.2c); only when one effect reads the word |
//! | `SkipNextUntap(word)` | the loop of the other word effects (CR 502.3, 611.2a) |
//!
//! The picks of an X-bounded word (`ObjSet::RunWord`, CR 601.2c, 107.3, 608.2b; design
//! 05 "X-bounded target word past eight places") are one more word: its set is `RUN_WORD sK, #n`
//! (the picks run after the body's `n` places) and its loop register is the register of the word's
//! own place (the body's first `TargetCount::start`), so the picks past eight places are read as a set.
//!
//! Damage of one amount to each pick of a run word loops the same way beside another act on the word (CR 120.3, 608.2f).
//!
//! A divided spell's damage over its run word (`Damage { Objects(RunWord), Share(place) }`, CR
//! 601.2d) loops the same way, and each pick's share is `RUN_SHARE rK, r<place>, #n`
//! (`damage::share`): the share of the run entry that holds the loop's object.
//!
//! A shuffled-in `Move` of a word of the controller's own cards loops the move
//! to the library top and shuffles once after `BATCH_CLOSE` (exec `NeedsFlush`); of a word
//! of the cards another target's player owns (`Owner(TargetPlayer(k))`), it shuffles the
//! library of that target's register `r<k>`.
//!
//! The word's registers but the first (its loop register) go back to the
//! allocator. Only the bodies that were refused for registers take this form,
//! so every routine that compiles without it is unchanged. The body keeps its
//! refusal when the word is read in any other way, or when a target of the word
//! has its information read (CR 608.2h).

use gx_ir::effect::{Body, Destination, Effect, Recipient, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_prog::filter::seats;

use super::{Compiled, Text, targets};
use crate::filter::Refusal;

/// The words of a body and the registers its targets keep.
#[derive(Clone)]
pub(super) struct Plan {
    /// One past the highest target register the body still reads on its own.
    pub(super) base: u8,
    /// The target indexes of each word, in the order the body names them.
    pub(super) words: Vec<Vec<u8>>,
    /// Whether exactly one effect reads the word at the top of the body.
    pub(super) once: Vec<bool>,
    /// The run word's place register and the entry of the targets run its picks start at
    /// (`ObjSet::RunWord`); its word is the one-entry `[place]`.
    pub(super) run: Option<(u8, u8)>,
}

/// The run word of body `b`: its place's register and the first entry of its picks.
fn run_of(b: &Body) -> Option<(u8, u8)> {
    let c = b.counts.first()?;
    Some((c.start, u8::try_from(b.targets.len()).ok()?))
}

/// The entry of `b`'s targets run where its run word's picks start, plus one (`Program::run_word`);
/// 0 when no effect of `b` reads a run word.
pub fn run_index(b: &Body) -> u8 {
    let has = plan(b).is_some_and(|p| p.words.iter().any(|w| is_run(w, p.run)));
    run_of(b).filter(|_| has).map_or(0, |(_, at)| at + 1)
}

/// [`run_index`] for the body of an activated or triggered ability (CR 602.2b, 603.3d, 700.2c).
pub fn ability_run_index(b: &Body) -> Result<u8, Refusal> {
    Ok(run_index(b))
}

/// The word `s` names: a union of targets, or the run word whose place is `run`.
fn word_of(s: &ObjSet, run: Option<(u8, u8)>) -> Option<Vec<u8>> {
    match (s, run) {
        (ObjSet::RunWord, Some((place, _))) => Some(vec![place]),
        // The run word's picks and other targets: the run first, then each target.
        (ObjSet::Union(v), Some((place, _))) if v.first() == Some(&ObjSet::RunWord) => {
            let others = v[1..].iter().map(|a| match a {
                ObjSet::One(ObjRef::Target(i)) if *i != place && *i < 8 => Some(*i),
                _ => None,
            });
            std::iter::once(Some(place)).chain(others).collect()
        }
        _ => union_of(s),
    }
}

/// The set an effect acts on, when it is one a word may be read by.
fn set_of(e: &mut Effect) -> Option<&mut ObjSet> {
    match e {
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Tap(s)
        | Effect::Untap(s)
        // CR 502.3, 611.2a: "those creatures don't untap during their controllers' next untap steps".
        | Effect::SkipNextUntap(s)
        | Effect::Move(s, _)
        // CR 701.6a, 608.2f: "counter up to four target spells".
        | Effect::Counter(s, _)
        | Effect::CounterWhen { on: s, .. }
        // CR 303.4i, 608.2f: "return up to two target Auras attached to that creature".
        | Effect::PutAttached { set: s, .. } => Some(s),
        // CR 615.1, 615.3: "prevent all [combat] damage that would be dealt to those creatures".
        Effect::PreventToObject(x) => Some(&mut x.set),
        Effect::AddCounters { on, .. } => Some(on),
        // CR 701.10e, 608.2f: "double the number of each kind of counter on any number of
        // target permanents", one act per pick of a run word.
        Effect::CountersWhole(s @ ObjSet::RunWord, ..) => Some(s),
        // CR 707.2, 608.2f: "for each of those creatures, create a token that's a copy".
        Effect::CreateTokenCopiesEach(k) => Some(&mut k.of),
        // CR 608.2c, 608.2f: "for each of X target permanents, ...", the body once per pick.
        Effect::ForEachObject(x) if matches!(x.set, ObjSet::RunWord | ObjSet::Union(_)) => {
            Some(&mut x.set)
        }
        // CR 400.6, 608.2f: "return two target creature cards to the battlefield".
        Effect::Library(l) => match &mut **l {
            gx_ir::library::Library::Put {
                from: gx_ir::library::Chosen::Set(s),
                to: gx_ir::library::Dest::Battlefield
                    | gx_ir::library::Dest::BattlefieldUnderOwner
                    | gx_ir::library::Dest::BattlefieldTurned(_),
                ..
            } => Some(s),
            _ => None,
        },
        // CR 508.1c: "only the chosen creatures can attack" is one effect of all of them.
        Effect::Continuous(c) if !crate::effects::only_these(c) => match &mut c.on {
            Recipient::Objects(s) => Some(s),
            _ => None,
        },
        // CR 601.2d, 608.2b: an amount divided over a run word's picks, each dealt its own share; or, CR 120.3,
        // 608.2f, the same to each of them beside another act on them.
        Effect::Damage {
            to: Recipient::Objects(s @ ObjSet::RunWord),
            ..
        } => Some(s),
        // CR 120.3, 608.2f: "deals damage to each of X target creatures".
        Effect::DamageFrom {
            to: Recipient::Objects(s),
            ..
        } => Some(s),
        Effect::KeywordAct(a) => match &mut **a {
            gx_ir::effect::KeywordAct::PhaseOut(s)
            | gx_ir::effect::KeywordAct::AirbendEach(s)
            | gx_ir::effect::KeywordAct::Suspect(s)
            | gx_ir::effect::KeywordAct::TurnFaceUp(s)
            | gx_ir::effect::KeywordAct::Unattach(s)
            | gx_ir::effect::KeywordAct::BecomeBlocked(s)
            | gx_ir::effect::KeywordAct::Unsuspect(s)
            | gx_ir::effect::KeywordAct::AttachChosen {
                host: gx_ir::effect::AttachHost::Each(s),
                ..
            } => Some(s),
            _ => None,
        },
        _ => None,
    }
}

/// The effects of `list` and of every mode of a modal one among them (CR 700.2c).
fn effects_mut(list: &mut [Effect]) -> Vec<&mut Effect> {
    let mut out = Vec::new();
    for e in list {
        match e {
            Effect::Modal(m) => out.extend(m.modes.iter_mut().flat_map(|(_, v)| v.iter_mut())),
            Effect::ModalPick(m) => {
                out.extend(m.modal.modes.iter_mut().flat_map(|(_, v)| v.iter_mut()))
            }
            Effect::ModalWeighted(m) => out.extend(
                m.pick
                    .modal
                    .modes
                    .iter_mut()
                    .flat_map(|(_, v)| v.iter_mut()),
            ),
            // CR 608.2c: "if you do, return the chosen cards": the arms of a branch.
            Effect::If {
                then, otherwise, ..
            } => {
                out.extend(effects_mut(then));
                out.extend(effects_mut(otherwise));
            }
            // CR 608.2d, 105.1: "the colour of your choice": each list of the choice.
            Effect::ChooseAmong(lists) => out.extend(lists.iter_mut().flat_map(|v| effects_mut(v))),
            // CR 608.2d: "you may attach them": the steps the yes leads to.
            Effect::May(v) => out.extend(effects_mut(v)),
            // CR 608.2c: a move whose objects a later instruction names.
            Effect::Kept(_, e) => out.extend(effects_mut(std::slice::from_mut(&mut **e))),
            e => out.push(e),
        }
    }
    out
}

/// The distinct targets of `s`, when it is a union of two or more of them.
fn union_of(s: &ObjSet) -> Option<Vec<u8>> {
    let ObjSet::Union(v) = s else {
        return None;
    };
    let mut out = Vec::with_capacity(v.len());
    for a in v {
        let ObjSet::One(ObjRef::Target(i)) = a else {
            return None;
        };
        if *i >= 8 || out.contains(i) {
            return None;
        }
        out.push(*i);
    }
    (out.len() > 1).then_some(out)
}

/// Whether `word` is the run word's, its place first.
fn is_run(word: &[u8], run: Option<(u8, u8)>) -> bool {
    run.is_some_and(|(place, _)| word.first() == Some(&place))
}

/// The text of `word` as a set in the body's debug form.
fn needle(word: &[u8], run: bool) -> String {
    if word.len() == 1 {
        return format!("{:?}", ObjSet::RunWord);
    }
    let arms = word
        .iter()
        .enumerate()
        .map(|(k, &i)| match k {
            0 if run => ObjSet::RunWord,
            _ => ObjSet::One(ObjRef::Target(i)),
        })
        .collect();
    format!("{:?}", ObjSet::Union(arms))
}

/// The text of `word` as a `CreateShield` `AnyOf(SameObject(...))` filter.
fn shield_needle(word: &[u8]) -> String {
    let arms = word
        .iter()
        .map(|&i| Filter::SameObject(ObjRef::Target(i)))
        .collect();
    format!("{:?}", Filter::AnyOf(arms))
}

/// The distinct targets of `f`, when it is `Filter::AnyOf` of two or more
/// `Filter::SameObject(ObjRef::Target(i))` arms (e.g. "damage dealt by those
/// creatures").
fn shield_union(f: &Filter) -> Option<Vec<u8>> {
    let Filter::AnyOf(v) = f else {
        return None;
    };
    let mut out = Vec::with_capacity(v.len());
    for a in v {
        let Filter::SameObject(ObjRef::Target(i)) = a else {
            return None;
        };
        if *i >= 8 || out.contains(i) {
            return None;
        }
        out.push(*i);
    }
    (out.len() > 1).then_some(out)
}

/// The refusal of a body whose targets hold every register: a word of any number may be cut short there (CR 601.2c).
pub(super) const CUT: &str = "compile:eight targets hold every register";

/// Whether refusal `e` of a body that has a word may be met by gathering it: the
/// registers ran out, or an effect that names objects one at a time met the
/// word as one set.
pub(super) fn wants(e: &str) -> bool {
    e == "compile:registers" || e == "compile:one object as a set" || e == super::results::THIS_WAY
}

/// `b` with each simultaneous batch of one act on single targets read as that
/// act on the union of the targets: the lowering of "put a counter on each of up
/// to X target creatures" is one arm per place, which a body that holds every
/// target register has no scratch left to compare, while the set form needs none
/// (CR 608.2f, 601.2c). `None` when no batch has that shape.
pub(super) fn fold(b: &Body) -> Option<Body> {
    let mut out = b.clone();
    fold_list(&mut out.effects).then_some(out)
}

/// [`fold`] of the instructions `list` and of what a player may do in it; whether one was read so.
fn fold_list(list: &mut [Effect]) -> bool {
    let mut any = false;
    for e in list {
        if let Effect::May(v) = e {
            any |= fold_list(v);
        }
        if let Effect::If {
            cond,
            then,
            otherwise,
        } = e
        {
            let sentinel =
                matches!(cond, Cond::OnEvent(k) if matches!(&**k, Cond::All(v) if v.is_empty()));
            if sentinel
                && otherwise.is_empty()
                && let Some(one) = one_act(then)
            {
                *e = one;
                any = true;
            }
        }
    }
    any
}

/// `e` with a creature effect on `Target(i)` read as the same on the set `One(Target(i))`
/// (the form a word's arms share); any other effect is as it was.
fn one_target(e: &Effect) -> Effect {
    match e {
        Effect::Continuous(c) => match c.on {
            Recipient::Target(i) => {
                let mut c = c.clone();
                c.on = Recipient::Objects(ObjSet::One(ObjRef::Target(i)));
                Effect::Continuous(c)
            }
            _ => e.clone(),
        },
        _ => e.clone(),
    }
}

/// The one act that `arms` repeat, each on a single target, over the union of those targets.
fn one_act(arms: &[Effect]) -> Option<Effect> {
    let mark = ObjSet::Union(Vec::new());
    let arms: Vec<Effect> = arms.iter().map(one_target).collect();
    let arms = arms.as_slice();
    let mut shape = arms.first()?.clone();
    *set_of(&mut shape)? = mark.clone();
    let mut names: Vec<u8> = Vec::with_capacity(arms.len());
    for a in arms {
        let mut x = a.clone();
        let s = set_of(&mut x)?;
        let ObjSet::One(ObjRef::Target(i)) = *s else {
            return None;
        };
        if names.contains(&i) {
            return None;
        }
        names.push(i);
        *s = mark.clone();
        if x != shape {
            return None;
        }
    }
    if names.len() < 2 {
        return None;
    }
    // Scoped wrong compile (CR 608.2f): the second place of the word is left out.
    if names.len() > 2 && crate::toggle::on("word-fold-skips-second") {
        names.remove(1);
    }
    *set_of(&mut shape)? = ObjSet::Union(
        names
            .iter()
            .map(|&i| ObjSet::One(ObjRef::Target(i)))
            .collect(),
    );
    Some(shape)
}

/// Compiles `b` again with its words gathered, when `first` was refused for
/// registers or a set (see [`wants`]); `first` stands when that fails too.
pub(super) fn retry(
    first: Result<Compiled, Refusal>,
    b: &Body,
    st: &crate::filter::Subtypes,
    at: (bool, gx_ir::filter::Zone, super::Kind<'_>),
) -> Result<Compiled, Refusal> {
    let Err(e) = &first else { return first };
    if !wants(e) {
        return first;
    }
    let folded = fold(b);
    let body = folded.as_ref().unwrap_or(b);
    // A gathered word leaves no set of what an act on it moved; the act on the union does (CR 608.2c).
    let whole = |out: Result<Compiled, Refusal>| match (&out, &folded) {
        (Err(e), Some(b)) if e == super::results::THIS_WAY => {
            super::compile_at(b, st, at, None).or(out)
        }
        _ => out,
    };
    whole(match plan(body) {
        Some(p) => match super::compile_at(body, st, at, Some(&p)) {
            // The word was read; what a put of it leaves asks for the second compile.
            Err(e) if e == super::results::THIS_WAY => Err(e),
            out => out.or(first),
        },
        None => first,
    })
}

/// The words of `b` to gather, or `None` when it has no word this form reads
/// or reads one another way.
pub(super) fn plan(b: &Body) -> Option<Plan> {
    let mut rest = b.clone();
    let mut words: Vec<Vec<u8>> = Vec::new();
    let mut top = Vec::new();
    let run = run_of(b);
    for e in effects_mut(&mut rest.effects) {
        if let Some(s) = set_of(e)
            && let Some(w) = word_of(s, run)
        {
            *s = ObjSet::Union(Vec::new());
            top.push(w.clone());
            if !words.contains(&w) {
                words.push(w);
            }
        } else if let Effect::CreateShield(x) = e
            && let Some(w) = shield_union(&x.sources)
        {
            x.sources = Filter::Any;
            top.push(w.clone());
            if !words.contains(&w) {
                words.push(w);
            }
        }
    }
    let text = format!("{:?}", b.effects);
    let only_here = words.iter().all(|w| {
        let hits = text.matches(&needle(w, is_run(w, run))).count()
            + if w.len() > 1 {
                text.matches(&shield_needle(w)).count()
            } else {
                0
            };
        hits == top.iter().filter(|x| *x == w).count()
    });
    let mask = words.iter().flatten().fold(0u8, |m, &i| m | 1 << i);
    if words.is_empty() || words.len() > 4 || !only_here || targets::info_mask(b) & mask != 0 {
        return None;
    }
    let loops = words.iter().map(|w| w[0] + 1).max().unwrap_or(0);
    let once = words
        .iter()
        .map(|w| top.iter().filter(|x| *x == w).count() == 1)
        .collect();
    Some(Plan {
        base: targets::used(&rest).max(loops),
        words,
        once,
        run,
    })
}

/// Gathers each word into its set register, before any other op (the copies of
/// moved targets may take registers of the word).
pub(super) fn gather(t: &mut Text<'_>) {
    let words = t.words().to_vec();
    for (k, w) in words.iter().enumerate() {
        let run = t.word.as_ref().and_then(|p| p.run);
        let rest = if let Some((_, at)) = run.filter(|_| is_run(w, run)) {
            // CR 601.2c, 608.2b: the live picks among the X entries from `at`.
            t.lines.push(format!("RUN_WORD s@W{k}@, #{at}"));
            // Wrong compile (CR 608.2c): the other targets of the set are left out of it.
            if crate::toggle::on("run-union-drops-others") {
                continue;
            }
            &w[1..]
        } else {
            t.lines.push(format!("SET_OP s@W{k}@, s@W{k}@, #0"));
            &w[..]
        };
        for i in rest {
            t.lines.push(format!("SET_ADD s@W{k}@, r{i}, #0"));
        }
    }
}

/// The register counting the picks of the run word `e` acts on that are still legal (CR 608.2b);
/// `None` when `e` reads none.
pub(crate) fn picks(e: &Effect, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    let mut arm = e.clone();
    let word = set_of(&mut arm)
        .filter(|s| **s == ObjSet::RunWord)
        .and_then(|s| gathered(s, t));
    let Some(word) = word else {
        return Ok(None);
    };
    let n = t.reg()?;
    t.lines.push(format!("COUNT_SET r{n}, {word}, #0"));
    Ok(Some(format!("r{n}")))
}

/// The set register of the word `s` names, when the body's words are gathered.
pub(super) fn gathered(s: &ObjSet, t: &Text<'_>) -> Option<String> {
    let w = word_of(s, t.word.as_ref()?.run)?;
    let k = t.words().iter().position(|x| *x == w)?;
    Some(format!("s@W{k}@"))
}

/// Whether a scoped wrong compile has the instruction `arm` act on the first target of its word only.
fn first_only(arm: &Effect) -> bool {
    let on = crate::toggle::on;
    match arm {
        // CR 707.2, 608.2f: copied.
        Effect::CreateTokenCopiesEach(_) => on("token-copy-word-first-only"),
        Effect::SkipNextUntap(_) => on("skip-untap-word-first-only"),
        // CR 608.2b, 400.6: put onto the battlefield.
        Effect::Library(_) | Effect::PutAttached { .. } => on("put-word-first-only"),
        // CR 120.3e, 608.2f: dealt damage.
        Effect::DamageFrom { .. } | Effect::Damage { .. } => on("damage-word-first-only"),
        // CR 702.26a: phases out.
        Effect::KeywordAct(a) => {
            matches!(**a, gx_ir::effect::KeywordAct::PhaseOut(_)) && on("phase-out-one-by-one")
        }
        // CR 701.15b, 611.2c: affected.
        Effect::Continuous(_) => on("continuous-word-first-only"),
        _ => false,
    }
}

/// `e`, when it reads a gathered word: the loop over the word's set.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    if t.words().is_empty() {
        return None;
    }
    if let Effect::CreateShield(x) = e
        && let Some(w) = shield_union(&x.sources)
        && let Some(k) = t.words().iter().position(|y| *y == w)
    {
        let first = w[0];
        let arm = Effect::CreateShield(Box::new(gx_ir::shield::CreatedShield {
            sources: Filter::SameObject(ObjRef::Target(first)),
            ..(**x).clone()
        }));
        return Some(each(&arm, first, k, c, t));
    }
    let mut arm = e.clone();
    let s = set_of(&mut arm)?;
    let w = word_of(s, t.word.as_ref().and_then(|p| p.run))?;
    let k = t.words().iter().position(|x| *x == w)?;
    let first = w[0];
    *s = ObjSet::One(ObjRef::Target(first));
    if first_only(&arm) {
        return Some(super::line(&arm, c, t));
    }
    if matches!(arm, Effect::Library(_)) {
        return Some(put(&arm, first, k, c, t));
    }
    Some(each(&arm, first, k, c, t))
}

/// Compiles the put `arm` on each member of word `k`, and leaves the permanents the whole word made
/// for a later instruction (CR 400.7, 608.2c).
fn put(
    arm: &Effect,
    first: u8,
    k: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let made = super::results::arriving(t)?;
    // The word's batch is collected whole: no put in it collects by itself.
    let apart = t.this_way.apart;
    t.this_way.apart = apart && made.is_none();
    let done = each(arm, first, k, c, t);
    t.this_way.apart = apart;
    done?;
    super::results::arrived(made, c, t)
}

/// A next-end-step return of the word `k`: its set is exiled in one batch and
/// one delayed trigger holds it (CR 603.7c).
fn held_return(k: usize, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    // Scoped wrong compile (CR 603.7c): one delayed return trigger per exiled object.
    if !t.this_way.ends() || crate::toggle::on("delayed-return-per-object") {
        return None;
    }
    if t.batched {
        return Some(Err(super::m1p::delayed::refused()));
    }
    let reg = match super::sacrifice::free_set(t, "delay") {
        Ok(reg) => reg,
        Err(e) => return Some(Err(e)),
    };
    let once = t.word.as_ref().and_then(|w| w.once.get(k)) == Some(&true);
    let tag = format!("s@W{k}@");
    if once {
        for l in t.lines.iter_mut() {
            *l = l.replace(&tag, &format!("s{reg}"));
        }
    } else {
        t.lines.push(format!("SET_OP s{reg}, {tag}, #1"));
    }
    Some(super::m1p::delayed::exile_held(reg, t))
}

fn word_dest(arm: &Effect) -> Option<Result<(u16, u16, bool), Refusal>> {
    match arm {
        Effect::Move(_, d) if !matches!(d, Destination::LibraryShuffled) => {
            let lib = matches!(
                d,
                Destination::LibraryTop
                    | Destination::LibraryTopYourOrder
                    | Destination::LibraryBottom
            );
            Some(super::dest::set_zone(*d).map(|(z, c)| (z, u16::from(c), lib)))
        }
        Effect::Destroy(_) => Some(Ok((3, 1, false))),
        _ => None,
    }
}

/// The word `k` moved as one set, its own, when a later instruction reads what arrived (CR 608.2c) or
/// another ability reads the cards exiled (CR 607.2a): a link row written while the batch is open
/// names a card that hasn't moved yet. `None` when the word is moved member by member.
fn as_one_set(
    arm: &Effect,
    k: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let links = matches!(arm, Effect::Move(_, d) if super::linked::writes(*d))
        // Scoped wrong compile (CR 607.2a): each pick is linked inside the batch that moves it.
        && !crate::toggle::on("word-exile-linked-in-batch");
    let once = t.word.as_ref().and_then(|w| w.once.get(k)) == Some(&true);
    if links && !once {
        return Some(Err("engine:linked exile in a batch".into()));
    }
    let dest = word_dest(arm)?;
    (once && (links || t.this_way.read())).then(|| move_set(dest, k, c, t))
}

/// [`as_one_set`]'s move to `dest`: the set keeps the cards that arrived, and they are linked.
fn move_set(
    dest: Result<(u16, u16, bool), Refusal>,
    k: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (zone, cause, lib) = dest?;
    let cause = cause | t.this_way.lki_flag();
    let reg = super::sacrifice::free_set(t, "move")?;
    let tag = format!("s@W{k}@");
    for l in t.lines.iter_mut() {
        *l = l.replace(&tag, &format!("s{reg}"));
    }
    c.library |= lib;
    super::sacrifice::capture(reg, true, t)?;
    // Scoped wrong compile (CR 610.3, 608.2c): the word's cards never move.
    if crate::toggle::on("moved-word-never-moves") {
        super::sacrifice::record_this_way_reg(t, reg);
        return Ok(());
    }
    t.lines.push(format!("MOVE_SET s{reg}, #{zone}, #{cause}"));
    super::sacrifice::record_this_way(t);
    super::linked::moved(reg, zone, t)
}

fn each(
    arm: &Effect,
    first: u8,
    k: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // CR 610.3, 603.7c: a next-end-step return exiles the whole word in one
    // batch and creates one delayed trigger holding the exiled set; an "until"
    // return links and records each member in turn.
    if matches!(arm, Effect::Move(_, Destination::Exile)) && t.this_way.returns() {
        // Scoped wrong compile (CR 603.7, 610.3): only the first target is exiled and returned.
        if crate::toggle::on("exile-word-first-only") {
            return super::line(arm, c, t);
        }
        if let Some(done) = held_return(k, t) {
            return done;
        }
        let head = t.pc();
        t.lines.push(String::new());
        super::line(arm, c, t)?;
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        t.lines[head] = format!("FOR_EACH_IN r{first}, s@W{k}@, #{end}");
        return Ok(());
    }
    if let Some(done) = as_one_set(arm, k, c, t) {
        return done;
    }
    // A move or destroy another instruction reads as "this way" collects its own set.
    if matches!(arm, Effect::Move(..) | Effect::Destroy(_)) && t.this_way.read() {
        return Err("compile:registers".into());
    }
    // CR 401.4: the owner arranges cards put into a library together.
    if let Effect::Move(_, d) = &arm
        && let Some(r) = super::word_library::gathered(*d, first, k, c, t)
    {
        return r;
    }
    // A shuffled-in move shuffles after the batch (exec `NeedsFlush`), once,
    // and only for a word whose owner every member shares (CR 701.24a, 400.3): the
    // controller's own cards, or a run word's cards of the player another target names
    // (its register); any other owner refuses.
    let run = t.word.as_ref().is_some_and(|p| p.run.is_some())
        && t.words().get(k).is_some_and(|w| w.len() == 1);
    let mut arm = arm.clone();
    let shuffle = match &mut arm {
        Effect::Move(_, d @ Destination::LibraryShuffled) => {
            let owner = t
                .targets
                .get(usize::from(first))
                .and_then(|s| super::dest::filter_owner_target(&s.filter))
                .filter(|&k| run && k != first);
            let seat = match owner {
                _ if super::dest::owner_is_you(first, t) => "ctx.controller".to_owned(),
                Some(k) => format!("r{k}"),
                None => {
                    return Err("engine:shuffle a set of several owners into libraries".into());
                }
            };
            *d = Destination::LibraryTop;
            Some(seat)
        }
        _ => None,
    };
    looped(&arm, first, k, shuffle, c, t)
}

/// [`each_of_word`]; damage to each member is one step, and leaves what it was dealt to for a later
/// instruction (CR 608.2c).
fn looped(
    arm: &Effect,
    first: u8,
    k: usize,
    shuffle: Option<String>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if super::flow::deals(arm) {
        let what = super::damage::COLLECTED;
        let step = |c: &mut Compiled, t: &mut Text<'_>| each_of_word(arm, first, k, shuffle, c, t);
        return super::results::acting(what, c, t, step);
    }
    each_of_word(arm, first, k, shuffle, c, t)
}

/// The loop over word `k`'s set that performs `arm` on each member (CR 608.2f), then
/// shuffles the library of seat `shuffle`, when there is one.
fn each_of_word(
    arm: &Effect,
    first: u8,
    k: usize,
    shuffle: Option<String>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // CR 608.2f: a word read inside a batch that is already open (the counters
    // of one instruction placed on two words) joins that batch, never nests one.
    // CR 121.2: cards drawn for the picks are drawn one at a time, so no batch is opened for them.
    let draws =
        matches!(arm, Effect::ForEachObject(x) if x.body.iter().all(super::each_object::draws_if));
    let own = !t.batched && !draws;
    if shuffle.is_some() && !own {
        return Err("compile:registers".into());
    }
    let was = t.batched;
    if own {
        t.lines.push("BATCH_OPEN".into());
        if !t.entering.is_empty() {
            t.batched = true;
        }
    }
    let head = t.pc();
    t.lines.push(String::new());
    let res = super::line(arm, c, t);
    t.batched = was;
    res?;
    if !t.after_batch.is_empty() {
        t.after_batch.clear();
        return Err("compile:registers".into());
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    players(arm, (first, k), c, t)?;
    if own {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(seat) = shuffle {
        t.lines.push(format!("SHUFFLE {seat}"));
    }
    t.lines[head] = format!("FOR_EACH_IN r{first}, s@W{k}@, #{end}");
    Ok(())
}

/// The loop over the players that word `k` names, `arm` performed on each, when it is a run word of "any target" (CR
/// 115.4): it stands in the batch of the loop over the objects (CR 608.2f). Any other word that may name a player is refused.
fn players(
    arm: &Effect,
    (first, k): (u8, usize),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let word = t.words().get(k).map_or(&[][..], |w| w);
    if !word
        .iter()
        .any(|&i| super::value::target_may_be_player(i, t.targets))
    {
        return Ok(());
    }
    let run = t.word.as_ref().and_then(|p| p.run);
    let any = |i: u8| {
        let kind = t.targets.get(usize::from(i)).map(|x| &x.kind);
        matches!(kind, Some(TargetKind::UpTo(TargetBase::Any, _)))
    };
    let Some((_, at)) = run.filter(|&(place, _)| *word == [place] && any(place)) else {
        return Err("compile:players among the targets of a word".into());
    };
    let mark = t.next;
    let head = t.pc();
    t.lines.push(String::new());
    super::line(arm, c, t)?;
    t.next = mark;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    let set = seats::PICKED | u16::from(at) << 8;
    t.lines[head] = format!("FOR_EACH_SEAT r{first}, #{set}, #{end}");
    Ok(())
}

/// Names each word's set register: the highest `s1..s5` no other op names.
pub(super) fn place(lines: &mut [String]) -> Result<(), Refusal> {
    if !lines.iter().any(|l| l.contains("s@W")) {
        return Ok(());
    }
    let mut used = [false; 6];
    for l in lines.iter() {
        for w in l.split(|ch: char| !ch.is_ascii_alphanumeric()) {
            if let Some(i) = w.strip_prefix('s').and_then(|n| n.parse::<usize>().ok())
                && i < 6
            {
                used[i] = true;
            }
        }
    }
    used[0] = true;
    for k in 0.. {
        let tag = format!("s@W{k}@");
        if !lines.iter().any(|l| l.contains(&tag)) {
            break;
        }
        let i = (1..6)
            .rev()
            .find(|&i| !used[i])
            .ok_or("compile:registers")?;
        used[i] = true;
        for l in lines.iter_mut() {
            *l = l.replace(&tag, &format!("s{i}"));
        }
    }
    Ok(())
}
