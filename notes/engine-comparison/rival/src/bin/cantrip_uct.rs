//! The neutral driver on cantrip: `Game::answer`, the options that look payable (`looks_payable`, as its own random seat
//! prunes), payment through its mana window and `pay::auto_pay`; `fork_for_search` for a copy, `checkpoint`/`goto` for undo.
use cantrip_engine::*;
use rival::{Card, Say, World, name};

#[derive(Clone, Debug)]
enum Opt { Pass, Act(ActionOption), Target(Target), Attack(usize, ObjectId), Block(ObjectId, ObjectId), Discard(ObjectId), Done, Forced }

#[derive(Clone)]
struct K {
    g: Game,
    marks: Vec<tree::NodeId>,
    chosen: Vec<ObjectId>,
    blocks: Vec<(ObjectId, ObjectId)>,
    from: usize,
    /// A spell being announced, whose target is asked for next (its action names it).
    casting: Option<ActionOption>,
    seat: usize,
    kind: usize,
}

fn adds(g: &Game, o: &ActionOption) -> Option<[u32; 6]> {
    let a = g.chars(o.source?).abilities().nth(o.index as usize)?;
    match g.cards.ability(a) { AbilityDef::Activated(d) if d.is_mana_ability() => { let mut n = [0u32; 6]; for (i, x) in d.adds.0.iter().enumerate().take(6) { n[i] = *x as u32; } Some(n) } _ => None }
}

impl K {
    fn card(&self, o: ObjectId) -> Card {
        match self.g.cards.get(self.g.state.obj(o).card).name {
            "Mountain" => Card::Mountain, "Forest" => Card::Forest, "Grizzly Bears" => Card::Creature, "Lightning Bolt" => Card::Burn, n => panic!("card {n}"),
        }
    }
    fn say_it(&mut self, a: Answer) {
        let r = self.g.pending().expect("a question");
        let (id, p) = (r.id, r.player);
        if let Err(e) = self.g.answer(id, p, a.clone()) { panic!("refused {a:?}: {e:?}"); }
        self.settle();
    }
    /// Answers payment questions, which are no decision.
    fn settle(&mut self) {
        loop {
            let Some(r) = self.g.pending() else { return };
            let a = match &r.kind {
                RequestKind::ChooseCostPayment { .. } => Answer::CostPayment(0),
                RequestKind::PayCosts { announcing: false, mana_abilities: true, remaining, options, .. } if !remaining.is_zero() => {
                    let tap = options.iter().find(|o| o.kind == ActionKind::ActivateAbility
                        && adds(&self.g, o).is_some_and(|a| Mana::ALL.iter().any(|&m| a[m as usize] > 0 && pay::pays(remaining, m))));
                    Answer::Act(Action::of(tap.expect("a land to tap")))
                }
                RequestKind::PayCosts { .. } => match pay::auto_pay(&self.g, r, &mut pay::PayPlan::default()) { Ok(Some(a)) => a, e => panic!("payment {e:?} at {:?}", r.kind) },
                _ => return,
            };
            let (id, p) = (r.id, r.player);
            self.g.answer(id, p, a).unwrap_or_else(|e| panic!("payment refused {e:?}"));
        }
    }
}

/// Every option alike and a level value: what its search costs without a network.
struct Uniform;
impl cantrip_ai::eval::Evaluator for Uniform {
    fn evaluate(&self, b: &cantrip_ai::eval::FeatureBatch) -> Result<cantrip_ai::eval::Outputs, cantrip_ai::EvalError> {
        Ok(cantrip_ai::eval::Outputs { value: vec![0.0; b.rows], policy: b.options.iter().map(|&(_, n)| vec![0.0; n]).collect(), aux: vec![[0.0; 2]; b.rows] })
    }
}

/// Its search alone, the loading of decklists and of the network left out.
#[inline(never)]
fn counted_searching(g: &Game, r: &Request, k: &cantrip_ai::Knowledge, e: &dyn cantrip_ai::eval::Evaluator, n: usize, prior: &cantrip_ai::Prior) -> cantrip_ai::net::Decision {
    use cantrip_ai::{cancel::CancelGuard, search};
    let t = std::time::Instant::now();
    let d = search::search(g, r, k, cantrip_obs::InfoMode::Decklist, cantrip_ai::record::table(), e, &search::Config::simulations(n), prior, &CancelGuard::default(), &search::WallClock).expect("a search answers");
    eprintln!("search wall_us {}", t.elapsed().as_micros());
    d
}

impl World for K {
    type Opt = Opt;
    fn kind(&self) -> usize { self.kind }
    fn seat(&self) -> usize { self.seat }
    fn options(&mut self, out: &mut Vec<Opt>) -> bool {
        out.clear();
        if self.g.is_over() { return false; }
        let r = self.g.pending().expect("a question");
        self.seat = r.player.0 as usize;
        self.kind = 1;
        if let Some(o) = &self.casting { out.extend(o.target_candidates.iter().map(|t| Opt::Target(*t))); return true; }
        match &r.kind {
            RequestKind::Priority { options } => {
                self.kind = 0;
                let advice = Advice::new(&self.g);
                out.push(Opt::Pass);
                out.extend(options.iter().filter(|o| match o.kind { ActionKind::PlayLand => true, ActionKind::CastSpell => looks_payable(&advice, r.player, o), _ => false }).map(|o| Opt::Act(o.clone())));
            }
            RequestKind::ChooseTarget { candidates, .. } => out.extend(candidates.iter().map(|t| Opt::Target(*t))),
            RequestKind::DeclareAttackers { eligible, .. } => {
                self.kind = 3;
                out.extend(eligible.iter().enumerate().skip(self.from).map(|(i, c)| Opt::Attack(i, *c)));
                out.push(Opt::Done);
            }
            RequestKind::DeclareBlockers { allowed, .. } => {
                self.kind = 4;
                out.extend(allowed.iter().filter(|(b, _)| !self.blocks.iter().any(|x| x.0 == *b)).map(|(b, a)| Opt::Block(*b, *a)));
                out.push(Opt::Done);
            }
            RequestKind::DiscardToHandSize { hand, .. } => out.extend(hand.iter().filter(|c| !self.chosen.contains(c)).map(|c| Opt::Discard(*c))),
            RequestKind::AssignCombatDamage { .. } | RequestKind::Mulligan { .. } | RequestKind::ChooseStartingPlayer { .. } => out.push(Opt::Forced),
            k => panic!("question {k:?}"),
        }
        true
    }
    fn act(&mut self, o: &Opt) {
        let a = match o {
            Opt::Pass => Answer::Pass,
            Opt::Act(o) if o.targets_required > 0 => { self.casting = Some(o.clone()); return; }
            Opt::Act(o) => Answer::Act(Action::of(o)),
            Opt::Target(t) => match self.casting.take() { Some(o) => Answer::Act(Action { targets: vec![*t], ..Action::of(&o) }), None => Answer::Targets(vec![*t]) },
            Opt::Attack(i, c) => { self.chosen.push(*c); self.from = i + 1; return; }
            Opt::Block(b, a) => { self.blocks.push((*b, *a)); return; }
            Opt::Discard(c) => {
                self.chosen.push(*c);
                let Some(RequestKind::DiscardToHandSize { count, .. }) = self.g.pending().map(|r| &r.kind) else { panic!("no discard question") };
                if self.chosen.len() < *count as usize { return; }
                Answer::Cards(std::mem::take(&mut self.chosen))
            }
            Opt::Done => match self.g.pending().map(|r| (&r.kind, r.player)) {
                Some((RequestKind::DeclareAttackers { .. }, p)) => {
                    self.from = 0;
                    let at = Target::Player(PlayerId(1 - p.0));
                    Answer::Attack(std::mem::take(&mut self.chosen).into_iter().map(|c| (c, at)).collect())
                }
                _ => Answer::Block(std::mem::take(&mut self.blocks)),
            },
            Opt::Forced => match &self.g.pending().expect("a question").kind {
                RequestKind::AssignCombatDamage { divisions } => Answer::Shares(DamageDivision::suggested_shares(divisions)),
                RequestKind::Mulligan { .. } => Answer::No,
                _ => Answer::Player(PlayerId(0)),
            },
        };
        self.say_it(a);
    }
    fn over(&self) -> bool { self.g.is_over() }
    fn winner(&self) -> Option<usize> { match self.g.state.outcome { Outcome::Won(p) => Some(p.0 as usize), _ => None } }
    fn turn(&self) -> u32 { self.g.state.turn.number }
    fn life(&self) -> [i64; 2] { [0, 1].map(|p| self.g.state.player(PlayerId(p)).life as i64) }
    fn first_main(&self) -> bool {
        self.casting.is_none() && matches!(self.g.pending().map(|r| (&r.kind, r.player)), Some((RequestKind::Priority { .. }, p)) if p == self.g.state.turn.active)
            && self.g.state.turn.step() == Step::PrecombatMain && self.g.state.stack.is_empty()
    }
    fn say(&self, o: &Opt) -> Say {
        match o {
            Opt::Pass => Say::Pass, Opt::Done => Say::Done, Opt::Discard(c) => Say::Discard(self.card(*c)),
            Opt::Act(a) => { let c = self.card(a.source.expect("source")); if a.kind == ActionKind::PlayLand { Say::Land(c) } else { Say::Cast(c) } }
            _ => Say::Other,
        }
    }
    fn field(&self) -> Vec<(usize, Card)> { self.g.state.battlefield().iter().map(|&o| (self.g.state.obj(o).owner.0 as usize, self.card(o))).collect() }
    fn own(&self, how: &str, n: u64) -> String {
        use cantrip_ai::{Knowledge, Prior, eval::{Evaluator, TractEvaluator}};
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../cantrip-rs"));
        let prior = Prior::from_decks(&root.join("decks")).expect("decklists");
        let eval: Box<dyn Evaluator> = match how {
            "uniform" => Box::new(Uniform),
            "tiny" => Box::new(TractEvaluator::load(&root.join("crates/cantrip-ai/tests/data/tiny"), cantrip_ai::record::table()).expect("the test network")),
            h => panic!("own search {h}"),
        };
        let r = self.g.pending().expect("a question").clone();
        let k = Knowledge::of(&self.g, r.player);
        let d = counted_searching(&self.g, &r, &k, &*eval, n as usize, &prior);
        let s = d.search.expect("searched");
        format!("simulations {} evaluations {} nodes {} positions {} game_nodes {} worlds {} encode_us {} evaluate_us {} answer {:?}", s.simulations, s.evaluations, s.nodes, s.positions, s.game_nodes, s.worlds, d.encode.as_micros(), d.evaluate.as_micros(), d.answer)
    }
    fn hands(&self) -> [usize; 2] { [0, 1].map(|p| self.g.state.zone(Zone::hand(PlayerId(p))).len()) }
    fn fork(&self) -> K { K { g: self.g.fork_for_search(), marks: Vec::new(), chosen: self.chosen.clone(), blocks: self.blocks.clone(), from: self.from, casting: self.casting.clone(), seat: self.seat, kind: self.kind } }
    fn mark(&mut self) -> u64 { self.marks.push(self.g.checkpoint()); self.marks.len() as u64 - 1 }
    fn back(&mut self, m: u64) {
        let at = self.marks[m as usize];
        self.g.goto(at);
        self.g.prune(&[at]);
        self.chosen.clear();
        self.blocks.clear();
        self.from = 0;
        self.casting = None;
    }
}

fn main() {
    rival::main(|libs, seed| {
        let decks: Vec<Vec<String>> = libs.iter().map(|d| d.iter().map(|c| name(*c).to_string()).collect()).collect();
        let g = deal(&decks, seed, false, Some(PlayerId(0))).expect("deal");
        let mut k = K { g, marks: vec![], chosen: vec![], blocks: vec![], from: 0, casting: None, seat: 0, kind: 0 };
        k.settle();
        k
    });
}
