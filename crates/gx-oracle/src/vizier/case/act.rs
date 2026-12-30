//! `gx-oracle::vizier::case::act`: the fixture actions gaussian drives
//! ([docs/compliance.md](../../../../../docs/compliance.md#driving)).

use super::{Act, Card, CastChoice, Payment, PickList, Reader, Zone, check_uuid, uns};
use crate::vizier::Refusal;
use crate::vizier::text::{Stmt, Tok, items, statements};

/// What a cast, activation, attack or block may carry after its subject.
#[derive(Default)]
struct Tail {
    as_alias: Option<String>,
    creating: Option<String>,
    targets: Vec<super::Target>,
    group_targets: Vec<super::Target>,
    groups: Vec<usize>,
    modes: Vec<u32>,
    choices: Vec<(u32, CastChoice)>,
    x: Option<u32>,
    divisions: Vec<u32>,
    /// `choice N = color C` of an activation: the colour it will be given.
    colour: Option<String>,
    costs: Vec<(&'static str, String)>,
    producing: Option<String>,
    /// The colour of each mana after the first.
    more: Vec<String>,
    /// `variable y = N`: how many objects are named to pay with.
    paid: Option<u32>,
    hold: bool,
    /// `face front|back` (CR 712.8b): `Some(true)` casts the back face.
    back: Option<bool>,
}

impl Tail {
    /// The colours after `producing`, one for each mana (CR 106.1b).
    fn take_colours(&mut self, t: &mut &[Tok]) -> Result<(), Refusal> {
        while let Some((Tok::Word(c), r)) = t.split_first()
            && super::COLOURS.contains(&c.as_str())
        {
            self.more.push(c.clone());
            *t = r;
        }
        if self.more.is_empty() {
            return Err(match t.first() {
                Some(other) => Refusal::unsupported("action:producing", format!("{other:?}")),
                None => Refusal::invalid("`producing` needs a mana colour"),
            });
        }
        if self.producing.replace(self.more.remove(0)).is_some() {
            return Err(Refusal::invalid("duplicate `producing`"));
        }
        Ok(())
    }

    /// `face front|back`: reads the word after `face`.
    fn take_face(&mut self, t: &mut &[Tok]) -> Result<(), Refusal> {
        let Some((v, r)) = t.split_first() else {
            return Err(Refusal::invalid("`face` needs `front` or `back`"));
        };
        *t = r;
        match self.back.replace(parse_face(v)?) {
            None => Ok(()),
            Some(_) => Err(Refusal::invalid("duplicate `face`")),
        }
    }

    /// The groups' targets become the spell's targets; without any, the group
    /// sizes mean nothing.
    fn close_groups(&mut self) {
        if self.group_targets.is_empty() {
            self.groups.clear();
        } else {
            self.targets = core::mem::take(&mut self.group_targets);
        }
    }
}

fn small(n: i64, what: &str) -> Result<u32, Refusal> {
    u32::try_from(n).map_err(|_| Refusal::invalid(format!("{what} {n}")))
}

impl Reader<'_> {
    pub(super) fn seed_aliases(&mut self, actions: &[Stmt]) {
        fn walk(toks: &[Tok], out: &mut std::collections::BTreeSet<String>) {
            for t in toks {
                match t {
                    Tok::Alias(a) => {
                        out.insert(a.clone());
                    }
                    Tok::Group(_, inner) => walk(inner, out),
                    _ => {}
                }
            }
        }
        for c in &self.case.cards {
            self.used_aliases.insert(c.alias.clone());
        }
        for s in actions {
            walk(&s.atoms, &mut self.used_aliases);
            if let Some(b) = &s.block {
                walk(b, &mut self.used_aliases);
            }
        }
    }

    fn fresh_alias(&mut self) -> String {
        loop {
            self.next_alias += 1;
            let cand = format!("direct_cast_{}", self.next_alias);
            if self.used_aliases.insert(cand.clone()) {
                return cand;
            }
        }
    }

    fn direct_card(&mut self, by: usize, id: &str, alias: String) -> Result<(), Refusal> {
        check_uuid(id)?;
        // A direct cast: the card starts in the caster's hand.
        self.case.cards.push(Card {
            oracle: id.to_string(),
            alias,
            owner: by,
            zone: Zone::Hand,
            ..Card::default()
        });
        Ok(())
    }

    /// `activate $x ability printed N ...`, or `... ability granted $g slot N ...`.
    fn activate(&self, by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        let (src, granted, n, tail) = match rest {
            [
                Tok::Alias(src),
                Tok::Word(w),
                Tok::Word(p),
                Tok::Int(n),
                tail @ ..,
            ] if w == "ability" && p == "printed" && *n >= 1 => (src, None, n, tail),
            [
                Tok::Alias(src),
                Tok::Word(w),
                Tok::Word(g),
                Tok::Alias(from),
                Tok::Word(slot),
                Tok::Int(n),
                tail @ ..,
            ] if w == "ability" && g == "granted" && slot == "slot" && *n >= 1 => {
                (src, Some(from.clone()), n, tail)
            }
            _ => return Err(uns("action:activate-form", s)),
        };
        let t = self.tail(tail, s.block.as_deref())?;
        if t.back.is_some() {
            return Err(Refusal::unsupported("action:face", src.clone()));
        }
        if t.as_alias.is_some() {
            return Err(Refusal::unsupported("action:activate-as", src.clone()));
        }
        if !t.choices.is_empty() {
            return Err(Refusal::unsupported("action:choosing-choice", "choice"));
        }
        Ok(Act::Activate {
            by,
            source: src.clone(),
            ability: small(*n, "ability")?,
            granted,
            creating: t.creating,
            targets: t.targets,
            groups: t.groups,
            modes: t.modes,
            divisions: t.divisions,
            costs: t.costs,
            producing: t.producing,
            more: t.more,
            x: t.x,
            colour: t.colour,
            hold: t.hold,
        })
    }

    pub(super) fn action(&mut self, s: &Stmt) -> Result<(), Refusal> {
        let a = &s.atoms;
        if let (Some(d @ ("checkpoint" | "assert_replay")), 1) = (s.word(0), a.len()) {
            self.case.actions.push(if d == "checkpoint" {
                Act::Checkpoint
            } else {
                Act::AssertReplay
            });
            return Ok(());
        }
        let by = self.player(a.first())?;
        self.first.get_or_insert(by);
        let rest = a.get(2..).unwrap_or(&[]);
        let act = match s.word(1) {
            Some("pass") if rest == [Tok::Word("priority".into())] => Act::Pass(by),
            Some("concede") if rest.is_empty() => Act::Concede(by),
            Some("keep") if rest == [Tok::Word("opening_hand".into())] => Act::Keep(by),
            Some("mulligan") if rest.is_empty() => Act::Mulligan(by),
            Some("variables") => Self::variables(by, rest, s)?,
            Some("cast") => self.cast(by, rest, s)?,
            Some("activate") => self.activate(by, rest, s)?,
            Some("play") => match rest {
                [Tok::Alias(c)] => Act::Play {
                    by,
                    card: c.clone(),
                    back: false,
                },
                [Tok::Alias(c), Tok::Word(f), v] if f == "face" => Act::Play {
                    by,
                    card: c.clone(),
                    back: parse_face(v)?,
                },
                [Tok::Alias(_), Tok::Word(f)] if f == "face" => {
                    return Err(Refusal::invalid("`face` needs `front` or `back`"));
                }
                _ => return Err(uns("action:play-form", s)),
            },
            Some("attack") => self.attack(by, rest, s)?,
            Some("block") => match rest {
                [Tok::Group('[', l), tail @ ..] => {
                    let hold = hold_only(tail, s)?;
                    let mut pairs = Vec::new();
                    for it in items(l) {
                        match it {
                            [Tok::Alias(b), Tok::Sym("->"), Tok::Alias(at)] => {
                                pairs.push((b.clone(), at.clone()))
                            }
                            _ => return Err(uns("action:block-form", s)),
                        }
                    }
                    Act::Block { by, pairs, hold }
                }
                _ => return Err(uns("action:block-form", s)),
            },
            Some("choose") => self.choose(by, rest, s)?,
            Some("payment") => self.payment(by, rest, s)?,
            Some("assign") => self.assign(by, rest, s)?,
            Some("cancel") => match rest {
                [Tok::Word(w)] if w == "decision" => Act::Cancel(by),
                _ => return Err(Refusal::unsupported("action:cancel", "cancel")),
            },
            Some("begin_cast") => Self::begin_cast(by, rest, s)?,
            Some("take") if rest == [Tok::Word("special_action".into())] => Act::EndEffect(by),
            Some("take") => return Err(uns("action:take", s)),
            _ => return Err(uns("action:verb", s)),
        };
        self.case.actions.push(act);
        Ok(())
    }

    /// `variables x = 1, y = 3`: each name, `=` and number, comma-separated.
    fn variables(by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        let mut values = Vec::new();
        for part in rest.split(|t| *t == Tok::Sym(",")) {
            match part {
                [Tok::Word(k), Tok::Sym("="), Tok::Int(n)] if *n >= 0 => {
                    values.push((k.clone(), small(*n, "variable")?));
                }
                _ => return Err(uns("action:variables", s)),
            }
        }
        Ok(Act::Variables { by, values })
    }

    /// `divisions N = [3, 2]`: each target's share of a divided amount.
    fn divisions(l: &[Tok]) -> Result<Vec<u32>, Refusal> {
        items(l)
            .into_iter()
            .map(|it| match it {
                [Tok::Int(n)] if *n >= 0 => small(*n, "division"),
                _ => Err(Refusal::invalid("divisions")),
            })
            .collect()
    }

    fn begin_cast(by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        match rest {
            [Tok::Alias(c)] => Ok(Act::BeginCast {
                by,
                card: c.clone(),
            }),
            _ => Err(uns("action:begin_cast", s)),
        }
    }

    fn payment(&self, by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        let col = |w: &str| super::COLOURS.contains(&w);
        let kind = match rest {
            [Tok::Word(w)] if w == "auto" => Payment::Auto,
            [Tok::Word(w)] if w == "cancel" => Payment::Cancel,
            [Tok::Word(w)] if w == "commit" => Payment::Commit,
            [Tok::Word(w), Tok::Word(c)] if w == "spend" && col(c) => Payment::Spend(c.clone()),
            [Tok::Word(w), Tok::Word(c), Tok::Word(f), Tok::Alias(src)]
                if w == "spend" && col(c) && f == "from" =>
            {
                Payment::SpendFrom(c.clone(), src.clone())
            }
            [Tok::Word(w), Tok::Word(c), Tok::Word(f), Tok::Int(n)]
                if w == "spend" && col(c) && f == "for" && *n >= 0 =>
            {
                Payment::SpendFor(c.clone(), small(*n, "requirement")?)
            }
            [Tok::Word(w), Tok::Alias(src)] if w == "activate" => Payment::Activate {
                source: src.clone(),
                sacrifice: None,
            },
            [
                Tok::Word(w),
                Tok::Alias(src),
                Tok::Word(sac),
                Tok::Alias(vic),
            ] if w == "activate" && sac == "sacrificing" => Payment::Activate {
                source: src.clone(),
                sacrifice: Some(vic.clone()),
            },
            [Tok::Word(w), ..] if w == "activate" => {
                return Err(Refusal::unsupported("action:payment-activate", w.clone()));
            }
            [Tok::Word(w), ..] if matches!(w.as_str(), "assist" | "contribute") => {
                return Err(Refusal::unsupported("action:payment-assist", w.clone()));
            }
            [Tok::Word(w), ..] if w == "activate_special" => {
                return Err(Refusal::unsupported("action:payment-special", w.clone()));
            }
            [Tok::Word(w), Tok::Alias(card)] if w == "splice" => Payment::Splice(card.clone()),
            [Tok::Word(w), ..] if w == "splice" => {
                return Err(Refusal::unsupported("action:payment-splice", w.clone()));
            }
            _ => return Err(uns("action:payment-form", s)),
        };
        Ok(Act::Payment { by, kind })
    }

    fn choose(&self, by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        if let Some(named) = self.choose_named(by, rest, s) {
            return named;
        }
        match rest {
            // `choose for $anchor choice N = VALUE`: one value or a pick list.
            [
                Tok::Word(f),
                Tok::Alias(of),
                Tok::Word(c),
                Tok::Int(_),
                Tok::Sym("="),
                v,
            ] if f == "for" && c == "choice" => Ok(match v {
                Tok::Group('[', l) => Act::ChooseMany {
                    by,
                    picks: self.choose_list(l, s)?,
                },
                Tok::Int(n) => Act::ChooseNumber {
                    by,
                    of: of.clone(),
                    n: *n,
                },
                v => match (self.target(std::slice::from_ref(v)), v) {
                    (Ok(value), _) => Act::Choose {
                        by,
                        of: of.clone(),
                        value,
                    },
                    (Err(_), Tok::Word(w)) => Act::ChooseWord {
                        by,
                        of: of.clone(),
                        word: w.clone(),
                    },
                    // A card's name (CR 201.4) keeps its quote, which no word has.
                    (Err(_), Tok::Str(n)) => Act::ChooseWord {
                        by,
                        of: of.clone(),
                        word: format!("\"{n}"),
                    },
                    (Err(_), _) => return Err(uns("action:choose-value", s)),
                },
            }),
            // `choose for $anchor choice N = color_words a b`: one word per choice.
            [
                Tok::Word(f),
                Tok::Alias(_),
                Tok::Word(c),
                Tok::Int(_),
                Tok::Sym("="),
                Tok::Word(k),
                words @ ..,
            ] if f == "for"
                && c == "choice"
                && matches!(k.as_str(), "color_words" | "basic_land_words")
                && !words.is_empty()
                && words.iter().all(|w| matches!(w, Tok::Word(_))) =>
            {
                Ok(Act::ChooseWords {
                    by,
                    words: words
                        .iter()
                        .filter_map(|w| match w {
                            Tok::Word(w) => Some(w.clone()),
                            _ => None,
                        })
                        .collect(),
                })
            }
            // `choose for $anchor choice N = ordered [...]`: trigger ordering or ordered picks.
            [
                Tok::Word(f),
                Tok::Alias(_),
                Tok::Word(c),
                Tok::Int(_),
                Tok::Sym("="),
                Tok::Word(o),
                Tok::Group('[', l),
            ] if f == "for" && c == "choice" && o == "ordered" => Ok(Act::ChooseOrdered {
                by,
                picks: self.choose_list(l, s)?,
            }),
            _ => Err(uns("action:choose-form", s)),
        }
    }

    /// `[]`, `[$a, $b]` (objects or players) or `[1, 3]` (one-based ordinals).
    fn choose_list(&self, l: &[Tok], s: &Stmt) -> Result<PickList, Refusal> {
        let entries = items(l);
        if entries.is_empty() {
            return Ok(PickList::Targets(Vec::new()));
        }
        if entries.iter().all(|it| matches!(it, [Tok::Int(_)])) {
            let mut ordinals = Vec::with_capacity(entries.len());
            for it in entries {
                if let [Tok::Int(n)] = it {
                    if *n < 1 {
                        return Err(Refusal::invalid(format!("choose ordinal {n}")));
                    }
                    ordinals.push(small(*n, "ordinal")?);
                }
            }
            return Ok(PickList::Ordinals(ordinals));
        }
        let mut targets = Vec::with_capacity(entries.len());
        for it in entries {
            targets.push(self.target(it).map_err(|_| uns("action:choose-value", s))?);
        }
        Ok(PickList::Targets(targets))
    }

    fn cast(&mut self, by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        // `cast prepared $x`: the copy of a prepared permanent's prepare spell (CR 723.3c).
        let (prepared, rest) = match rest {
            [Tok::Word(p), tail @ ..] if p == "prepared" && matches!(tail, [Tok::Alias(_), ..]) => {
                (true, tail)
            }
            _ => (false, rest),
        };
        let (card, tail) = match rest {
            [
                Tok::Word(o),
                Tok::Str(id),
                Tok::Word(w),
                Tok::Alias(x),
                tail @ ..,
            ] if o == "oracle" && w == "as" => {
                self.direct_card(by, id, x.clone())?;
                (x.clone(), tail)
            }
            [Tok::Word(o), Tok::Str(id), tail @ ..] if o == "oracle" => {
                let alias = self.fresh_alias();
                self.direct_card(by, id, alias.clone())?;
                (alias, tail)
            }
            [Tok::Alias(x), tail @ ..] => (x.clone(), tail),
            _ => return Err(uns("action:cast-form", s)),
        };
        let t = self.tail(tail, s.block.as_deref())?;
        if t.producing.is_some() {
            return Err(Refusal::unsupported("action:cast-producing", card));
        }
        if t.creating.is_some() {
            return Err(Refusal::unsupported("action:creating", card));
        }
        if t.colour.is_some() {
            return Err(Refusal::unsupported("action:choosing-choice", "choice"));
        }
        Ok(Act::Cast {
            by,
            card,
            alias: t.as_alias,
            targets: t.targets,
            groups: t.groups,
            modes: t.modes,
            choices: t.choices,
            costs: t.costs,
            x: t.x,
            divisions: t.divisions,
            hold: t.hold,
            back: t.back == Some(true),
            prepared,
        })
    }

    fn attack(&mut self, by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        let [Tok::Group('[', l), Tok::Word(at_w), at, tail @ ..] = rest else {
            return Err(uns("action:attack-form", s));
        };
        if at_w != "at" {
            return Err(uns("action:attack-form", s));
        }
        let (bands, tail) = band_groups(tail, s)?;
        let hold = hold_only(tail, s)?;
        let mut attackers = Vec::new();
        for it in items(l) {
            match it {
                [Tok::Alias(x)] => attackers.push((x.clone(), None)),
                [Tok::Alias(x), Tok::Sym("->"), d] => {
                    let d = self.target(std::slice::from_ref(d))?;
                    attackers.push((x.clone(), Some(d)));
                }
                _ => return Err(uns("action:attack-form", s)),
            }
        }
        let at = self.target(std::slice::from_ref(at))?;
        Ok(Act::Attack {
            by,
            attackers,
            at,
            bands,
            hold,
        })
    }

    fn assign(&self, by: usize, rest: &[Tok], s: &Stmt) -> Result<Act, Refusal> {
        let [
            Tok::Word(kind),
            Tok::Word(from_w),
            Tok::Alias(src),
            Tok::Sym("="),
            Tok::Group('[', l),
            tail @ ..,
        ] = rest
        else {
            return Err(uns("action:assign-form", s));
        };
        if kind != "combat_damage" || from_w != "from" {
            return Err(uns("action:assign-form", s));
        }
        let hold = hold_only(tail, s)?;
        let mut shares = Vec::new();
        for it in items(l) {
            match it {
                [who, Tok::Sym(":"), Tok::Int(n)] => {
                    let target = self
                        .target(std::slice::from_ref(who))
                        .map_err(|_| uns("action:assign-form", s))?;
                    shares.push((target, small(*n, "damage")?));
                }
                _ => return Err(uns("action:assign-form", s)),
            }
        }
        Ok(Act::Assign {
            by,
            source: src.clone(),
            shares,
            hold,
        })
    }

    /// `as $x`, `creating $x`, `targeting T[, T]`, `producing COLOUR`, `hold`
    /// and `choosing { ... }`, in any order.
    fn tail(&self, mut t: &[Tok], block: Option<&[Tok]>) -> Result<Tail, Refusal> {
        let mut out = Tail::default();
        while let Some((first, rest)) = t.split_first() {
            t = rest;
            match first {
                Tok::Word(w) if w == "hold" => out.hold = true,
                Tok::Word(w) if w == "face" => out.take_face(&mut t)?,
                Tok::Word(w) if w == "as" => match t.split_first() {
                    Some((Tok::Alias(a), r)) => {
                        if out.as_alias.replace(a.clone()).is_some() {
                            return Err(Refusal::invalid("duplicate `as`"));
                        }
                        t = r;
                    }
                    _ => return Err(Refusal::invalid("`as` needs an alias")),
                },
                Tok::Word(w) if w == "creating" => match t.split_first() {
                    Some((Tok::Alias(a), r)) => {
                        if out.creating.replace(a.clone()).is_some() {
                            return Err(Refusal::invalid("duplicate `creating`"));
                        }
                        t = r;
                    }
                    Some((other, _)) => {
                        return Err(Refusal::unsupported(
                            "action:creating",
                            format!("{other:?}"),
                        ));
                    }
                    None => return Err(Refusal::invalid("`creating` needs an alias")),
                },
                Tok::Word(w) if w == "producing" => out.take_colours(&mut t)?,
                Tok::Word(w) if w == "targeting" => loop {
                    let Some((one, r)) = t.split_first() else {
                        return Err(Refusal::invalid("`targeting` needs a target"));
                    };
                    out.targets.push(self.target(std::slice::from_ref(one))?);
                    t = r;
                    match t.split_first() {
                        Some((Tok::Sym(","), r)) => t = r,
                        _ => break,
                    }
                },
                Tok::Word(w) if w == "choosing" => {}
                Tok::Word(w) => {
                    return Err(Refusal::unsupported("action:modifier", w.clone()));
                }
                other => {
                    return Err(Refusal::unsupported(
                        "action:modifier",
                        format!("{other:?}"),
                    ));
                }
            }
        }
        for c in statements(block.unwrap_or(&[]))? {
            self.choosing(&c, &mut out)?;
        }
        out.close_groups();
        // `variable y` counts the objects the case names to pay with, and says nothing they do not.
        if out.paid.is_some_and(|n| n as usize != out.costs.len()) {
            return Err(Refusal::unsupported("action:choosing", "variable"));
        }
        Ok(out)
    }

    fn choosing(&self, c: &Stmt, out: &mut Tail) -> Result<(), Refusal> {
        match (c.word(0), c.atoms.get(1..).unwrap_or(&[])) {
            (Some("target_group"), [Tok::Int(_), Tok::Sym("="), Tok::Group('[', l)]) => {
                out.groups.push(items(l).len());
                for it in items(l) {
                    out.group_targets.push(self.target(it)?);
                }
            }
            (Some("mode_group"), [Tok::Int(_), Tok::Sym("="), Tok::Group('[', l)]) => {
                for it in items(l) {
                    match it {
                        [Tok::Word(m), Tok::Int(n)] if m == "mode" && *n >= 1 => {
                            out.modes.push(small(*n, "mode")?)
                        }
                        _ => return Err(Refusal::invalid("mode_group")),
                    }
                }
            }
            (Some("divisions"), [Tok::Int(_), Tok::Sym("="), Tok::Group('[', l)]) => {
                out.divisions = Self::divisions(l)?;
            }
            (Some("variable"), [Tok::Word(x), Tok::Sym("="), Tok::Int(n)]) if x == "x" => {
                out.x = Some(small(*n, "x")?)
            }
            (Some("variable"), [Tok::Word(y), Tok::Sym("="), Tok::Int(n)]) if y == "y" => {
                out.paid = Some(small(*n, "y")?)
            }
            (
                Some(k @ ("sacrifice" | "discard" | "exile" | "return")),
                [Tok::Sym("="), what @ (Tok::Alias(_) | Tok::Group('[', _))],
            ) => named_costs(k, what, &mut out.costs)?,
            (Some("choice"), [Tok::Int(idx), Tok::Sym("="), rest @ ..]) if *idx >= 0 => {
                let n = small(*idx, "choice")?;
                match rest {
                    [Tok::Word(m), Tok::Word(col)]
                        if m == "mana" && super::COLOURS.contains(&col.as_str()) =>
                    {
                        if out.producing.replace(col.clone()).is_some() {
                            return Err(Refusal::invalid("duplicate `producing`"));
                        }
                    }
                    [Tok::Word(w)] if w == "true" || w == "false" => {
                        out.choices.push((n, CastChoice::Bool(w == "true")));
                    }
                    [Tok::Int(k)] if *k >= 0 => {
                        out.choices
                            .push((n, CastChoice::Count(small(*k, "choice")?)));
                    }
                    [Tok::Word(m), Tok::Word(c)]
                        if m == "color" && super::COLOURS[..5].contains(&c.as_str()) =>
                    {
                        if out.colour.replace(c.clone()).is_some() {
                            return Err(Refusal::invalid("duplicate `color`"));
                        }
                    }
                    [Tok::Word(p)] if (self.seat)(p).is_some() => {
                        out.choices
                            .push((n, CastChoice::Player(self.player(Some(&rest[0]))?)));
                    }
                    _ => return Err(Refusal::unsupported("action:choosing-choice", "choice")),
                }
            }
            (Some(k), _) => {
                let kind = match k {
                    "choice" => "action:choosing-choice",
                    "exile" => "action:choosing-exile",
                    _ => "action:choosing",
                };
                return Err(Refusal::unsupported(kind, k.to_string()));
            }
            _ => return Err(Refusal::invalid("choosing")),
        }
        Ok(())
    }
}

/// The objects `what` names to pay the cost `k`: one alias or a list.
fn named_costs(
    k: &str,
    what: &Tok,
    costs: &mut Vec<(&'static str, String)>,
) -> Result<(), Refusal> {
    let key = cost_key(k);
    let one = [what.clone()];
    let named = match what {
        Tok::Group(_, l) => items(l),
        _ => vec![&one[..]],
    };
    let kind = if k == "exile" {
        "action:choosing-exile"
    } else {
        "action:choosing"
    };
    for it in named {
        match it {
            [Tok::Alias(o)] => costs.push((key, o.clone())),
            _ => return Err(Refusal::unsupported(kind, k.to_string())),
        }
    }
    Ok(())
}

fn cost_key(k: &str) -> &'static str {
    match k {
        "sacrifice" => "sacrifice",
        "discard" => "discard",
        "return" => "return",
        _ => "exile",
    }
}

fn parse_face(t: &Tok) -> Result<bool, Refusal> {
    match t {
        Tok::Word(w) if w == "front" => Ok(false),
        Tok::Word(w) if w == "back" => Ok(true),
        other => Err(Refusal::invalid(format!("face {other:?}"))),
    }
}

/// The `band [$a, $b]` groups leading an attack's tail, and what follows.
fn band_groups<'t>(
    mut tail: &'t [Tok],
    s: &Stmt,
) -> Result<(Vec<Vec<String>>, &'t [Tok]), Refusal> {
    let mut bands = Vec::new();
    while let [Tok::Word(w), Tok::Group('[', l), rest @ ..] = tail
        && w == "band"
    {
        let mut band = Vec::new();
        for it in items(l) {
            match it {
                [Tok::Alias(x)] => band.push(x.clone()),
                _ => return Err(uns("action:attack-form", s)),
            }
        }
        bands.push(band);
        tail = rest;
    }
    Ok((bands, tail))
}

fn hold_only(tail: &[Tok], s: &Stmt) -> Result<bool, Refusal> {
    match tail {
        [] => Ok(false),
        [Tok::Word(h)] if h == "hold" => Ok(true),
        _ => Err(uns("action:modifier", s)),
    }
}
