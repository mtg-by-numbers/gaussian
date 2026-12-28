//! The neutral driver on vizier: `MagicEngine` in Search mode, its history trimmed after each command as its own search
//! does, offers listed without a view (`neutral_shim.rs`), payment by its `AutoPay`.
use rival::{Card, Say, World, name};
use std::sync::Arc;
use vizier_core::{ActorId, ClientCommandId, MatchId, ObjectId, PlayerId};
use vizier_magic::state::{StepKind, ZoneKind};
use vizier_magic::{BlockAssignment, CardPack, CommandOrigin, ExecutionMode, MagicCommand, MagicCommandMeta, MagicEngine, MagicOutcome, ManaPaymentChoice, PendingObjectGroupDecision, PendingTargetDecision, Target, VisibleActionKind};

#[derive(Clone, Debug)]
enum Opt { Pass, Land(ObjectId), Cast(ObjectId), Target(Target), Attack(usize, ObjectId), Block(ObjectId, ObjectId), Discard(ObjectId), Done, Damage }

/// A question the engine is waiting on.
#[derive(Clone)]
enum Open { No, Targets(PendingTargetDecision), Discard(PendingObjectGroupDecision) }

#[derive(Clone)]
struct V {
    e: MagicEngine,
    next: u64,
    meta: Option<MagicCommandMeta>,
    open: Open,
    pack: Arc<CardPack>,
    /// The declaration or discard under way: cards chosen, blocks, the next attacker offered.
    chosen: Vec<ObjectId>,
    blocks: Vec<BlockAssignment>,
    from: usize,
    seat: usize,
    kind: usize,
}

impl V {
    fn card(&self, o: ObjectId) -> Card {
        let state = self.e.state();
        let def = state.objects().get(o).and_then(|o| o.representation.card_like()).and_then(|c| c.card_definition()).expect("a card");
        match self.pack.name_for_definition(def).expect("name") {
            "Mountain" => Card::Mountain, "Forest" => Card::Forest, "Grizzly Bears" => Card::Creature, "Lightning Bolt" => Card::Burn,
            n => panic!("card {n}"),
        }
    }
    fn fresh(&mut self, player: usize) -> MagicCommandMeta {
        self.next += 1;
        MagicCommandMeta {
            match_id: self.e.match_id(), command_id: ClientCommandId(self.next), actor: ActorId(player as u64 + 1),
            player: PlayerId(player as u32 + 1), base_revision: self.e.state().revision(), origin: CommandOrigin::Player,
        }
    }
    fn submit(&mut self, meta: MagicCommandMeta, c: MagicCommand) {
        #[cfg(debug_assertions)]
        eprintln!("{c:?}");
        let said = if cfg!(feature = "trace") { format!("{c:?}") } else { String::new() };
        let mut out = self.e.submit(meta, c);
        loop {
            self.open = Open::No;
            match out {
                MagicOutcome::Committed(_) => break,
                MagicOutcome::Suspended(d) => { self.open = Open::Targets(d); break; }
                MagicOutcome::SuspendedObjectGroup(d) => { self.open = Open::Discard(d); break; }
                MagicOutcome::SuspendedPayment(p) => {
                    out = self.e.submit(meta, MagicCommand::ChoosePayment { decision_id: p.id, decision_revision: p.expected_revision, choice: ManaPaymentChoice::auto_pay() });
                }
                o => panic!("outcome {o:?} to {said} open {:?}", self.e.open_decision()),
            }
        }
        self.meta = Some(meta);
        self.e.experimental_trim_search_history();
    }
    fn send(&mut self, c: MagicCommand) {
        let m = self.fresh(self.seat);
        self.submit(m, c);
    }
}

impl World for V {
    type Opt = Opt;
    fn kind(&self) -> usize { self.kind }
    fn seat(&self) -> usize { self.seat }
    fn options(&mut self, out: &mut Vec<Opt>) -> bool {
        out.clear();
        if self.over() { return false; }
        self.kind = 1;
        match &self.open {
            Open::Targets(d) => {
                self.seat = d.authority.0 as usize - 1;
                out.extend(d.groups[0].legal_targets.iter().map(|t| Opt::Target(*t)));
                return true;
            }
            Open::Discard(d) => {
                self.seat = d.authority.0 as usize - 1;
                out.extend(d.candidates.iter().filter(|c| !self.chosen.contains(c)).map(|c| Opt::Discard(*c)));
                return true;
            }
            Open::No => {}
        }
        if let Some(p) = self.e.neutral_actor() {
            self.kind = 0;
            self.seat = p.0 as usize - 1;
            let (offers, projection) = self.e.neutral_offers(p);
            for o in &offers {
                let source = || projection.resolve(o.source.expect("source")).expect("object");
                match o.kind {
                    VisibleActionKind::PassPriority => out.push(Opt::Pass),
                    VisibleActionKind::PlayLand => out.push(Opt::Land(source())),
                    VisibleActionKind::CastSpell => out.push(Opt::Cast(source())),
                    _ => {}
                }
            }
            return true;
        }
        let active = self.e.neutral_active().expect("active player");
        let other = PlayerId(3 - active.0);
        let step = self.e.neutral_step();
        let find = |p: PlayerId, k: VisibleActionKind| {
            let (offers, projection) = self.e.neutral_offers(p);
            offers.iter().find(|o| o.kind == k).map(|o| o.object_candidates.iter().map(|h| projection.resolve(*h).expect("object")).collect::<Vec<_>>())
        };
        match step {
            Some(StepKind::DeclareAttackers) => {
                let all = find(active, VisibleActionKind::DeclareAttackers).expect("attackers");
                out.extend(all.iter().enumerate().skip(self.from).map(|(i, c)| Opt::Attack(i, *c)));
                out.push(Opt::Done);
                self.seat = active.0 as usize - 1;
                self.kind = 3;
            }
            Some(StepKind::DeclareBlockers) => {
                let all = find(other, VisibleActionKind::DeclareBlockers).expect("blockers");
                let attackers = self.e.neutral_attackers();
                for b in all.iter().filter(|b| !self.blocks.iter().any(|x| x.blocker == **b)) {
                    out.extend(attackers.iter().map(|a| Opt::Block(*b, *a)));
                }
                out.push(Opt::Done);
                self.seat = other.0 as usize - 1;
                self.kind = 4;
            }
            Some(StepKind::CombatDamage) => {
                let p = if find(active, VisibleActionKind::AssignCombatDamage).is_some() { active } else { other };
                self.seat = p.0 as usize - 1;
                out.push(Opt::Damage);
            }
            s => panic!("no ordinary decision at {s:?}"),
        }
        true
    }
    fn act(&mut self, o: &Opt) {
        // A search replays answers without listing: whose they are is read from the state.
        match o {
            Opt::Pass | Opt::Land(_) | Opt::Cast(_) => self.seat = self.e.neutral_actor().expect("priority").0 as usize - 1,
            Opt::Attack(..) => self.seat = self.e.neutral_active().expect("active").0 as usize - 1,
            Opt::Block(..) => self.seat = 2 - self.e.neutral_active().expect("active").0 as usize,
            Opt::Done => {
                let a = self.e.neutral_active().expect("active").0 as usize;
                self.seat = if self.e.neutral_step() == Some(StepKind::DeclareAttackers) { a - 1 } else { 2 - a };
            }
            _ => {}
        }
        match o {
            Opt::Pass => self.send(MagicCommand::PassPriority),
            Opt::Land(c) => self.send(MagicCommand::PlayLand { object: *c }),
            Opt::Cast(c) => self.send(MagicCommand::CastSpell { object: *c }),
            Opt::Target(t) => {
                let Open::Targets(d) = std::mem::replace(&mut self.open, Open::No) else { panic!("no target question") };
                let m = self.meta.expect("the cast");
                self.submit(m, d.choose_single(*t).expect("target"));
            }
            Opt::Attack(i, c) => { self.chosen.push(*c); self.from = i + 1; }
            Opt::Block(b, a) => self.blocks.push(BlockAssignment { blocker: *b, attacker: *a }),
            Opt::Discard(c) => {
                self.chosen.push(*c);
                let Open::Discard(d) = self.open.clone() else { panic!("no discard question") };
                if self.chosen.len() == d.maximum as usize {
                    let c = MagicCommand::ChooseObjectGroup { decision_id: d.id, decision_revision: d.expected_revision, objects: std::mem::take(&mut self.chosen) };
                    // The answer keeps the suspended command's identity and names the player who chooses.
                    let m = MagicCommandMeta { actor: ActorId(u64::from(d.authority.0)), player: d.player, ..self.meta.expect("the pass") };
                    self.submit(m, c);
                }
            }
            Opt::Done if self.e.neutral_step() == Some(StepKind::DeclareAttackers) => {
                self.from = 0;
                let attackers = std::mem::take(&mut self.chosen);
                self.send(MagicCommand::DeclareAttackers { attacker_defenders: vec![], attackers, defender: PlayerId(2 - self.seat as u32), bands: vec![] });
            }
            Opt::Done => {
                let blocks = std::mem::take(&mut self.blocks);
                self.send(MagicCommand::DeclareBlockers { blocks });
            }
            Opt::Damage => {
                let active = self.e.neutral_active().expect("active");
                let mut p = active;
                let mut assignments = self.e.neutral_damage(p);
                if assignments.is_empty() { p = PlayerId(3 - active.0); assignments = self.e.neutral_damage(p); }
                self.seat = p.0 as usize - 1;
                self.send(MagicCommand::AssignCombatDamage { assignments });
            }
        }
    }
    fn over(&self) -> bool { self.e.has_ended() }
    fn winner(&self) -> Option<usize> { match self.e.project(PlayerId(1)).terminal?.winners.as_slice() { [p] => Some(p.0 as usize - 1), _ => None } }
    fn turn(&self) -> u32 { self.e.neutral_turn() as u32 }
    fn life(&self) -> [i64; 2] { [1, 2].map(|p| self.e.state().root_instance().players[&PlayerId(p)].life.get()) }
    fn first_main(&self) -> bool { matches!(self.open, Open::No) && self.e.neutral_first_main() }
    fn say(&self, o: &Opt) -> Say {
        match o {
            Opt::Pass => Say::Pass, Opt::Done => Say::Done, Opt::Land(c) => Say::Land(self.card(*c)), Opt::Cast(c) => Say::Cast(self.card(*c)),
            Opt::Discard(c) => Say::Discard(self.card(*c)), _ => Say::Other,
        }
    }
    fn field(&self) -> Vec<(usize, Card)> {
        let s = self.e.state();
        let at = s.active_flow_context().unwrap().location(ZoneKind::Battlefield, None).unwrap();
        s.objects().iter().filter(|(_, o)| o.location == at).map(|(id, o)| (match &o.role { vizier_magic::state::ObjectRole::Permanent(p) => p.base_controller.0 as usize - 1, _ => 9 }, self.card(id))).collect()
    }
    fn own(&self, how: &str, n: u64) -> String {
        use vizier_magic::bot_search::{DecisionPosition, MaterialEvaluator, SearchLimits, belief_mcts_steps, belief_minimax};
        let root = DecisionPosition::new(vizier_magic::HypotheticalPosition::from_engine(self.e.clone()));
        let eval = MaterialEvaluator::new((*self.pack).clone());
        // The limits of its own node bench, the node budget apart.
        let limits = SearchLimits { max_depth: 8, max_nodes: n, max_rules_work: 10_000_000, work_per_transition: 4_096, actions_per_node: 64, table_entries: 65_536, deadline: None };
        let me = self.e.neutral_actor().expect("priority");
        let r = match how {
            "alphabeta" => belief_minimax(&[root], &eval, me, limits),
            "mcts" => belief_mcts_steps(&[root], &eval, me, limits, |p| p.position().clone()),
            h => panic!("own search {h}"),
        };
        let r = r.unwrap_or_else(|e| panic!("its search failed: {e:?}"));
        format!("depth {} interrupted {} {:?} action {:?}", r.completed_depth, r.interrupted, r.stats, r.action)
    }
    fn hands(&self) -> [usize; 2] {
        let s = self.e.state();
        [1, 2].map(|p| { let at = s.active_flow_context().unwrap().location(ZoneKind::Hand, Some(PlayerId(p))).unwrap(); s.objects().iter().filter(|(_, o)| o.location == at).count() })
    }
}

fn main() {
    let path = std::env::var("PACK").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../vizier/fixtures/cardpacks/vertical-slice.vzc").into());
    let pack = CardPack::load(std::path::Path::new(&path), None).expect("pack");
    rival::main(|libs, _seed| {
        let decks = [0usize, 1].map(|p| (PlayerId(p as u32 + 1), libs[p].iter().rev().map(|c| pack.id_for_name(name(*c)).expect("card")).collect::<Vec<_>>()));
        let mut e = MagicEngine::new_with_opening_hands(MatchId(*b"neutral-uct-0001"), [1; 32], pack.clone(), decks, 7).expect("deal");
        e.set_execution_mode(ExecutionMode::Search);
        e.set_work_budget(4096).expect("budget");
        V { e, next: 0, meta: None, open: Open::No, pack: Arc::new(pack.clone()), chosen: vec![], blocks: vec![], from: 0, seat: 0, kind: 0 }
    });
}
