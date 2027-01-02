//! `gx-scenario::run::engine::mutant::cr_compile`: the first lane's wrong compiles, the wrong
//! engines that break the producer itself (docs/hld/16-scenarios.md, "Oracle
//! faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompile;
    /// "Can't block ..." compiles with no blocker side: no creature may block
    /// the attackers it names (wrong, CR 509.1b).
    CantBlockEveryBlocker,
    /// "Can block only creatures with flying" lowers as "can't block
    /// creatures with flying": the `Not` dropped (wrong, CR 509.1b).
    CantBlockOnlyInverted,
    /// A real Vehicle lowers with no printed power and toughness, so the
    /// crewed permanent is a 0/0 creature and dies (wrong, CR 301.7b, 704.5f).
    VehicleSizeDropped,
    /// "Can't attack you or planeswalkers you control" lowers as "can't
    /// attack you": the walkers dropped (wrong, CR 508.1c).
    AttackWalkersAsPlayers,
    /// "Can't attack unless defending player controls [a permanent]" lowers
    /// with no permanent filter: any permanent will do (wrong, CR 508.1c).
    AttackUnlessFilterDropped,
    /// "That much" in the body of a trigger on life gained reads one, whatever
    /// the amount (wrong, CR 119.3).
    LifeThatMuchReadsOne,
    /// "Attacked with three or more creatures this turn" counts the creatures
    /// that entered, not those declared as attackers (wrong, CR 508.1a).
    AttackedCountReadsEntries,
    /// "The exiled card's toughness" reads the spell's own toughness, not the
    /// card an earlier instruction moved (wrong, CR 608.2h, 400.7).
    MovedPropertyReadsSource,
    /// A static's "committed a crime this turn" reads the tally of descents,
    /// so a crime never turns it on (wrong, CR 700.13).
    TallyStaticReadsDescended,
    /// A static's "committed a crime this turn" has a minimum of zero, so it
    /// holds with no crime (wrong, CR 611.3a, 700.13).
    TallyStaticNoMinimum,
    /// "A creature enchanted player controls" lowers as "a creature you
    /// control": the Aura's own controller (wrong, CR 303.4, 109.5).
    EnchantedControlsReadsYou,
    /// "How many times you descended this turn" counts the creatures that
    /// entered, not the permanent cards that reached the graveyard (wrong,
    /// CR 700.11).
    DescentsThisTurnReadsEntries,
    /// "This artifact or another artifact entered this turn" leaves out the
    /// source itself (wrong, CR 400.7).
    ThisOrAnotherLeavesOutSource,
    /// "Your commanders" in any zone lowers with only its battlefield arm, so
    /// a commander in the command zone or another hidden zone is not read
    /// (wrong, CR 903.3e).
    CommanderAnyZoneCommandZoneDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CantBlockEveryBlocker,
        &["509.1b"],
        &[
            "a-real-creature-can-block-only-creatures-with-flying",
            "a-real-aura-lets-the-enchanted-creature-block-only-flyers",
            "a-real-creature-cant-be-blocked-by-smaller-creatures",
        ],
    ),
    (
        M::CantBlockOnlyInverted,
        &["509.1b"],
        &[
            "a-real-creature-can-block-only-creatures-with-flying",
            "a-real-aura-lets-the-enchanted-creature-block-only-flyers",
        ],
    ),
    (
        M::VehicleSizeDropped,
        &["702.122"],
        &["a-real-vehicle-crewed-is-a-noncreature-next-turn"],
    ),
    (
        M::AttackWalkersAsPlayers,
        &["802.3a"],
        &["a-real-aura-bars-attacking-you-and-your-planeswalkers"],
    ),
    (
        M::LifeThatMuchReadsOne,
        &["119.3"],
        &[
            "a-real-trigger-on-life-gained-loses-the-life-that-much",
            "a-real-trigger-on-an-opponents-life-lost-gains-the-life-that-much",
        ],
    ),
    (
        M::AttackedCountReadsEntries,
        &["508.1a"],
        &["a-real-land-plays-its-card-after-three-creatures-attacked"],
    ),
    (
        M::AttackUnlessFilterDropped,
        &["802.3a"],
        &["a-real-creature-attacks-only-a-player-who-controls-an-island"],
    ),
    (
        M::MovedPropertyReadsSource,
        &["608.2h"],
        &["a-real-spell-reads-the-toughness-of-the-card-it-exiled"],
    ),
    (
        M::EnchantedControlsReadsYou,
        &["302.4c"],
        &["a-curse-shrinks-only-the-creatures-the-enchanted-player-controls"],
    ),
    (
        M::TallyStaticReadsDescended,
        &["700.13"],
        &["a-real-static-bonus-holds-while-a-crime-is-committed-this-turn"],
    ),
    (
        M::TallyStaticNoMinimum,
        &["700.13"],
        &["a-real-static-bonus-holds-while-a-crime-is-committed-this-turn"],
    ),
    (
        M::DescentsThisTurnReadsEntries,
        &["700.11"],
        &["a-real-end-step-tokens-count-the-descents-this-turn"],
    ),
    (
        M::ThisOrAnotherLeavesOutSource,
        &["602.5"],
        &["a-real-ability-needs-an-entry-under-its-controllers-control"],
    ),
    (
        M::CommanderAnyZoneCommandZoneDropped,
        &["903.3e"],
        &["a-real-animated-land-is-as-big-as-the-greatest-commander-mana-value"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CantBlockEveryBlocker, "gx-compile::combat"),
    (M::CantBlockOnlyInverted, "gx-front::lower::rule"),
    (M::VehicleSizeDropped, "gx-front::lower"),
    (M::AttackWalkersAsPlayers, "gx-front::lower::rule"),
    (M::AttackUnlessFilterDropped, "gx-front::lower::rule"),
    (M::LifeThatMuchReadsOne, "gx-front::lower::dmgtrig"),
    (M::AttackedCountReadsEntries, "gx-front::lower::history"),
    (M::MovedPropertyReadsSource, "gx-compile::routine::arith"),
    (
        M::TallyStaticReadsDescended,
        "gx-front::lower::statics::cond",
    ),
    (M::TallyStaticNoMinimum, "gx-front::lower::statics::cond"),
    (M::EnchantedControlsReadsYou, "gx-compile::filter"),
    (
        M::CommanderAnyZoneCommandZoneDropped,
        "gx-front::lower::filter",
    ),
    // The seat the atom reads is filled in `gx-view` (a static's scope).
    (M::EnchantedControlsReadsYou, "gx-view::chars"),
    (M::DescentsThisTurnReadsEntries, "gx-front::lower::arith"),
    (M::ThisOrAnotherLeavesOutSource, "gx-front::lower::history"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CantBlockEveryBlocker => "cant-block-every-blocker",
        M::CantBlockOnlyInverted => "cant-block-only-inverted",
        M::VehicleSizeDropped => "vehicle-size-dropped",
        M::AttackWalkersAsPlayers => "attack-walkers-as-players",
        M::AttackUnlessFilterDropped => "attack-unless-filter-dropped",
        M::LifeThatMuchReadsOne => "life-trigger-amount-one",
        M::AttackedCountReadsEntries => "attacked-count-reads-entries",
        M::MovedPropertyReadsSource => "moved-property-reads-source",
        M::TallyStaticReadsDescended => "tally-static-reads-descended",
        M::TallyStaticNoMinimum => "tally-static-no-minimum",
        M::EnchantedControlsReadsYou => "enchanted-controls-reads-you",
        M::DescentsThisTurnReadsEntries => "descents-this-turn-reads-creatures-entered",
        M::ThisOrAnotherLeavesOutSource => "this-or-another-leaves-out-the-source",
        M::CommanderAnyZoneCommandZoneDropped => "any-zone-command-zone-dropped",
    }
}

impl super::Mutation {
    /// The wrong-compile toggle this mutation turns on while the oracle card
    /// table is built (`None` for the real engine and every other group).
    pub const fn compile_toggle(self) -> Option<&'static str> {
        match self {
            Self::CrCompile(m) => Some(toggle(m)),
            Self::CrCompileA(m) => Some(super::cr_compile_a::toggle(m)),
            Self::CrCompileB(m) => Some(super::cr_compile_b::toggle(m)),
            Self::M1State(m) => super::m1_state::toggle(m),
            Self::M1pReveal(m) => super::m1p_reveal::toggle(m),
            Self::CrCompileC(m) => Some(super::cr_compile_c::toggle(m)),
            Self::CrCompile700(m) => Some(super::cr_compile_700::toggle(m)),
            Self::CrCompileSortE2(m) => Some(super::cr_compile_sort_e2::toggle(m)),
            Self::CrCompilePrepare(m) => Some(super::cr_compile_prepare::toggle(m)),
            Self::CrCompileAssimilate(m) => Some(super::cr_compile_assimilate::toggle(m)),
            Self::CrCompileKw2a(m) => Some(super::cr_compile_kw2a::toggle(m)),
            Self::CrCompileKw2b(m) => Some(super::cr_compile_kw2b::toggle(m)),
            Self::CrCompileWordLibrary(m) => Some(super::cr_compile_word_library::toggle(m)),
            Self::CrCompileUnblocked(m) => Some(super::cr_compile_unblocked::toggle(m)),
            Self::CrCompileDmgBy(m) => Some(super::cr_compile_dmgby::toggle(m)),
            Self::CrCompileAttacksAlone(m) => Some(super::cr_compile_attacks_alone::toggle(m)),
            Self::CrCompileMayBy(m) => Some(super::cr_compile_mayby::toggle(m)),
            Self::CrCompileChooseAct(m) => Some(super::cr_compile_choose_act::toggle(m)),
            Self::CrCompileChooseObjs(m) => Some(super::cr_compile_choose_objs::toggle(m)),
            Self::CrCompileSearchInBody(m) => Some(super::cr_compile_search_in_body::toggle(m)),
            Self::CrCompileD(m) => Some(super::cr_compile_d::toggle(m)),
            Self::CrCompileFramesA(m) => Some(super::cr_compile_frames_a::toggle(m)),
            Self::CrCompileR8(m) => Some(super::cr_compile_r8::toggle(m)),
            Self::CrCompileKeywordAct(m) => super::cr_compile_keyword_act::toggle(m),
            Self::CrCompileManifest(m) => Some(super::cr_compile_manifest::toggle(m)),
            Self::CrCompilePopulate(m) => Some(super::cr_compile_populate::toggle(m)),
            Self::CrCompileRedirect(m) => Some(super::cr_compile_redirect::toggle(m)),
            Self::CrCompileCountersEach(m) => Some(super::cr_compile_counters_each::toggle(m)),
            Self::CrCompileAfterRead(m) => Some(super::cr_compile_after_read::toggle(m)),
            Self::CrCompileFirstAttack(m) => Some(super::cr_compile_first_attack::toggle(m)),
            Self::CrCompileIncubate(m) => Some(super::cr_compile_incubate::toggle(m)),
            Self::GoadReal(m) => super::goad_real::toggle(m),
            Self::GoadSets(m) => super::goad_sets::toggle(m),
            Self::Mobilize(m) => super::mobilize::toggle(m),
            Self::Encore(m) => super::encore::toggle(m),
            Self::ChosenColour(m) => Some(super::chosen_colour::toggle(m)),
            Self::AnyNumberLower(m) => Some(super::any_number_lower::toggle(m)),
            Self::ChosenType(m) => Some(super::chosen_type::toggle(m)),
            Self::CrCompileRing(m) => Some(super::cr_compile_ring::toggle(m)),
            Self::CrCompileMayMill(m) => Some(super::cr_compile_may_mill::toggle(m)),
            Self::CrCompilePreventEach(m) => Some(super::cr_compile_prevent_each::toggle(m)),
            Self::LookTaken(m) => Some(super::look_taken::toggle(m)),
            Self::TokenSized(m) => Some(super::token_sized::toggle(m)),
            Self::ShuffleThisWay(m) => Some(super::shuffle_this_way::toggle(m)),
            Self::CdaSplit(m) => super::cda_split::toggle(m),
            Self::DefenderToughness(m) => super::defender_toughness::toggle(m),
            Self::Cr702RealA(m) => super::cr_702_real_a::toggle(m),
            Self::Cr701RealB(m) => Some(super::cr_701_real_b::toggle(m)),
            Self::DrawUpTo(m) => Some(super::draw_up_to::toggle(m)),
            Self::MayBecame(m) => Some(super::may_became::toggle(m)),
            Self::SecondInstance(m) => Some(super::second_instance::toggle(m)),
            Self::EnterCounters(m) => Some(super::enter_counters::toggle(m)),
            Self::EngEventSubject(m) => Some(super::eng_event_subject::toggle(m)),
            Self::EngAgainCompile(m) => Some(super::eng_again_compile::toggle(m)),
            Self::EngGrantedMechanic(m) => Some(super::eng_granted_mechanic::toggle(m)),
            Self::EngGrantedRowShared(m) => Some(super::eng_granted_row_shared::toggle(m)),
            Self::EquipVariants(m) => Some(super::equip_variants::toggle(m)),
            Self::EngCostFilter(m) => Some(super::eng_cost_filter::toggle(m)),
            Self::Lo8Trig(m) => super::lo8_trig::toggle(m),
            Self::CastFromCond(m) => super::cast_from_cond::toggle(m),
            Self::CastZoneEvent(m) => super::cast_zone_event::toggle(m),
            Self::CascadeGiven(m) => Some(super::cascade_given::toggle(m)),
            Self::ReplProgramFilter(m) => super::repl_program_filter::toggle(m),
            Self::CastMainPhase(m) => Some(super::cast_main_phase::toggle(m)),
            Self::NoteObjects(m) => Some(super::note_objects::toggle(m)),
            Self::SearchUpTo(m) => Some(super::search_up_to::toggle(m)),
            Self::FaceDownHeld(m) => super::face_down_held::toggle(m),
            Self::KeptPlayer(m) => super::kept_player::toggle(m),
            Self::M1pCombat(m) => super::m1p_combat::toggle(m),
            Self::EngAttackingToken(m) => super::eng_attacking_token::toggle(m),
            Self::EngCoinFlip(m) => super::eng_coin_flip::toggle(m),
            Self::CopySpell(m) => super::copy_spell::toggle(m),
            Self::M1pFight(m) => Some(super::m1p_fight::toggle(m)),
            Self::M1pMyriad(m) => Some(super::m1p_myriad::toggle(m)),
            Self::M1pMana(m) => super::m1p_mana::toggle(m),
            Self::RealKw702(m) => super::real_kw_702::toggle(m),
            Self::EngEscape(m) => super::eng_escape::toggle(m),
            _ => self.later_toggle(),
        }
    }

    /// [`Self::compile_toggle`] for the rest of the groups: a new group's line
    /// goes here, so that no one function outgrows the length cap.
    const fn later_toggle(self) -> Option<&'static str> {
        match self {
            Self::EngYardCost(m) => super::eng_yard_cost::toggle(m),
            Self::CgapCosts(m) => super::cgap_costs::toggle(m),
            Self::M1pCountedColour(m) => Some(super::m1p_counted_colour::toggle(m)),
            Self::CompileTargetRange(m) => Some(super::compile_target_range::toggle(m)),
            Self::CompileTypeEdits(m) => super::compile_type_edits::toggle(m),
            Self::StaticDevotion(m) => super::static_devotion::toggle(m),
            Self::CounterMoves(m) => Some(super::counter_moves::toggle(m)),
            Self::CompilePhaseOutOne(m) => super::compile_phase_out_one::toggle(m),
            Self::CompileCounterNames(m) => Some(super::compile_counter_names::toggle(m)),
            Self::CompileSecret(m) => Some(super::compile_secret::toggle(m)),
            Self::RulesSortG(m) => super::rules_sort_g::toggle(m),
            Self::KwActHeard(m) => super::kw_act_heard::toggle(m),
            Self::RandomDiscard(m) => super::random_discard::toggle(m),
            Self::DiscardPicked(m) => Some(super::discard_picked::toggle(m)),
            Self::RevealSet(m) => Some(super::reveal_set::toggle(m)),
            Self::DieRoll(m) => Some(super::die_roll::toggle(m)),
            Self::PrintedName(m) => Some(super::printed_name::toggle(m)),
            Self::ExcessCompile(m) => Some(super::excess_compile::toggle(m)),
            Self::CombatLeaves(m) => Some(super::combat_leaves::toggle(m)),
            Self::ExchangeControl(m) => Some(super::exchange_control::toggle(m)),
            Self::SubjectIfOther(m) => Some(super::subject_if_other::toggle(m)),
            Self::CountedPayment(m) => Some(super::counted_payment::toggle(m)),
            Self::PaidObject(m) => Some(super::paid_object::toggle(m)),
            Self::CrCompileDamagedObject(m) => Some(super::cr_compile_damaged_object::toggle(m)),
            Self::TopCard(m) => Some(super::top_card::toggle(m)),
            Self::SkipThisTurn(m) => Some(super::skip_this_turn::toggle(m)),
            Self::PickSet(m) => super::pick_set::toggle(m),
            Self::CrCompilePreventAmounts(m) => Some(super::cr_compile_prevent_amounts::toggle(m)),
            Self::EngMeld(m) => super::eng_meld::toggle(m),
            Self::WhileSource(m) => super::while_source::toggle(m),
            Self::EngPhasedDurations(m) => super::eng_phased_durations::toggle(m),
            Self::CrCompileCountersWhole(m) => Some(super::cr_compile_counters_whole::toggle(m)),
            Self::CrCompilePersist(m) => Some(super::cr_compile_persist::toggle(m)),
            Self::CrCompileDiscard(m) => Some(super::cr_compile_discard::toggle(m)),
            // The rule-wide "durations never end" (CR 611.2b) breaks a real
            // effect that lasts while its source stays the same way.
            Self::Cr2Delayed(super::cr2_delayed::M::DurationsNeverEnd) => {
                Some("while-source-never-ends")
            }
            Self::LookCount(m) => Some(super::look_count::toggle(m)),
            Self::CrCompileDevotion(m) => Some(super::cr_compile_devotion::toggle(m)),
            Self::LookEvery(m) => Some(super::look_every::toggle(m)),
            Self::EnterColour(m) => Some(super::enter_colour::toggle(m)),
            Self::EnterSum(m) => Some(super::enter_sum::toggle(m)),
            Self::M1pCouldProduce(m) => Some(super::m1p_could_produce::toggle(m)),
            Self::Craft(m) => super::craft::toggle(m),
            Self::M1pEmblem(m) => Some(super::m1p_emblem::toggle(m)),
            Self::CrReal5(m) => super::cr_real_5::toggle(m),
            Self::EngDefendingPlayer(m) => Some(super::eng_defending_player::toggle(m)),
            Self::PayByDoing(m) => Some(super::pay_by_doing::toggle(m)),
            Self::CrKeywords6(m) => Some(super::cr_keywords_6::toggle(m)),
            Self::CrRealKwSix(m) => super::cr_real_kw_six::toggle(m),
            Self::ChooseWhenYouDo(m) => Some(super::choose_when_you_do::toggle(m)),
            Self::RevealTop(m) => Some(super::reveal_top::toggle(m)),
            Self::Cr1xxA(m) => super::cr_1xx_a::toggle(m),
            Self::CrLeftC(m) => super::cr_left_c::toggle(m),
            Self::CrLeftB(m) => super::cr_left_b::toggle(m),
            Self::Cr702RealB(m) => super::cr_702_real_b::toggle(m),
            Self::CrRealKwC(m) => super::cr_real_kw_c::toggle(m),
            Self::PutEffect(m) => Some(super::put_effect::toggle(m)),
            Self::M1T5(m) => super::m1_t5::toggle(m),
            Self::Deck098Arrived(m) => super::deck_098_arrived::toggle(m),
            Self::Cr711Real(m) => super::cr_711_real::toggle(m),
            Self::CrKeywords1(m) => super::cr_keywords_1::toggle(m),
            Self::Deck096A2(m) => super::deck_096_a_2::toggle(m),
            Self::CrKeywords3(m) => super::cr_keywords_3::toggle(m),
            Self::Deck096A(m) => super::deck_096_a::toggle(m),
            Self::Deck098A(m) => super::deck_098_a::toggle(m),
            Self::ThisWaySet(m) => Some(super::this_way_set::toggle(m)),
            Self::CardSetColours(m) => Some(super::card_set_colours::toggle(m)),
            Self::Empower(m) => Some(super::empower::toggle(m)),
            Self::AdaptBolster(m) => Some(super::adapt_bolster::toggle(m)),
            Self::AscendExploit(m) => Some(super::ascend_exploit::toggle(m)),
            Self::Firebending(m) => Some(super::firebending::toggle(m)),
            Self::Sunburst(m) => Some(super::sunburst::toggle(m)),
            Self::CrCompileSuspect(m) => Some(super::cr_compile_suspect::toggle(m)),
            Self::RevealUntil(m) => Some(super::reveal_until::toggle(m)),
            Self::EarlierReads(m) => Some(super::earlier_reads::toggle(m)),
            Self::LookPlaces(m) => Some(super::look_places::toggle(m)),
            _ => self.newest_toggle(),
        }
    }

    /// [`Self::later_toggle`], split for its length: new mutants go here.
    const fn newest_toggle(self) -> Option<&'static str> {
        match self {
            Self::EngMutate(m) => super::eng_mutate::toggle(m),
            Self::WhenYouDoAct(m) => Some(super::when_you_do_act::toggle(m)),
            Self::GiverCost(m) => super::giver_cost::toggle(m),
            Self::EngCaused(m) => super::eng_caused::toggle(m),
            Self::EngEarlierTurns(m) => super::eng_earlier_turns::toggle(m),
            Self::EngWatchRecords(m) => super::eng_watch_records::toggle(m),
            Self::AttackedPlayers(m) => super::attacked_players::toggle(m),
            Self::Soulbond(m) => super::soulbond::toggle(m),
            Self::ExiledWithPermit(m) => super::exiled_with_permit::toggle(m),
            Self::Paradigm(m) => super::paradigm::toggle(m),
            Self::BanPeriod(m) => super::ban_period::toggle(m),
            Self::MoreVotes(m) => super::more_votes::toggle(m),
            Self::BanKept(m) => super::ban_kept::toggle(m),
            Self::NamedPlayer(m) => super::named_player::toggle(m),
            Self::GivenKeyword(m) => super::given_keyword::toggle(m),
            Self::Cipher(m) => super::cipher::toggle(m),
            Self::CountExt(m) => super::count_ext::toggle(m),
            Self::ResultApart(m) => Some(super::result_apart::toggle(m)),
            Self::BeamMeUp(m) => Some(super::beam_me_up::toggle(m)),
            Self::FlipCards(m) => super::flip_cards::toggle(m),
            Self::TimeTravel(m) => super::time_travel::toggle(m),
            Self::PlayerCant(m) => Some(super::player_cant::toggle(m)),
            Self::UntapSkip(m) => Some(super::untap_skip::toggle(m)),
            Self::BlockCapacity(m) => Some(super::block_capacity::toggle(m)),
            Self::CrCompileLess(m) => Some(super::cr_compile_less::toggle(m)),
            Self::EachDefender(m) => Some(super::each_defender::toggle(m)),
            Self::AttackWithEither(m) => Some(super::attack_with_either::toggle(m)),
            Self::CrCompileDrawn(m) => Some(super::cr_compile_drawn::toggle(m)),
            Self::CrCompileNextTime(m) => Some(super::cr_compile_next_time::toggle(m)),
            Self::PaidExileLink(m) => Some(super::paid_exile_link::toggle(m)),
            Self::EnteringIfCreature(m) => super::entering_if_creature::toggle(m),
            Self::SearchZones(m) => super::search_zones::toggle(m),
            Self::CrCompileStackAbility(m) => Some(super::cr_compile_stack_ability::toggle(m)),
            Self::Cr2Queries(super::cr2_queries::M::TargetCountLegalOnly) => {
                Some("target-count-legal-only")
            }
            Self::Cr2Queries(super::cr2_queries::M::TargetsAnyAsOnly) => {
                Some("targets-any-as-only")
            }
            Self::EngStanding(m) => super::eng_standing::toggle(m),
            Self::EngNumber(m) => super::eng_number::toggle(m),
            Self::EngCardConditions(m) => super::eng_card_conditions::toggle(m),
            Self::ManaNamedCost(m) => Some(super::mana_named_cost::toggle(m)),
            Self::CardOwnCreatureTypes(m) => super::card_own_creature_types::toggle(m),
            Self::EnterBecomes(m) => super::enter_becomes::toggle(m),
            _ => self.rule_wide_toggle(),
        }
    }

    /// The compile toggle of a wrong reading of what is done, played or caused.
    const fn act_toggle(self) -> Option<&'static str> {
        match self {
            Self::ActsHeard(m) => super::acts_heard::toggle(m),
            Self::KeptObject(m) => super::kept_object::toggle(m),
            Self::MayImpossible(m) => super::may_impossible::toggle(m),
            Self::EngOnceEachTurn(m) => super::eng_once_each_turn::toggle(m),
            Self::PlaysHeard(m) => super::plays_heard::toggle(m),
            Self::EngCombatWindow(m) => super::eng_combat_window::toggle(m),
            Self::CausedRules(m) => super::caused_rules::toggle(m),
            Self::ManaXColour(m) => super::mana_x_colour::toggle(m),
            Self::ManaAmong(m) => super::mana_among::toggle(m),
            Self::EventFacts(m) => super::event_facts::toggle(m),
            Self::SmallLimits(m) => super::small_limits::toggle(m),
            Self::CameInstead(m) => super::came_instead::toggle(m),
            Self::LibraryEnds(m) => super::library_ends::toggle(m),
            Self::OwnFlash(m) => super::own_flash::toggle(m),
            Self::AsResolves(m) => super::as_resolves::toggle(m),
            Self::DrawWhole(m) => super::draw_whole::toggle(m),
            Self::EngJumpStart(m) => super::eng_jump_start::toggle(m),
            Self::Attach(m) => super::attach::toggle(m),
            _ => None,
        }
    }

    /// The compile toggle of a wrong loop over seats or objects.
    const fn loop_toggle(self) -> Option<&'static str> {
        match self {
            Self::BoundCount(m) => Some(super::bound_count::toggle(m)),
            Self::MovedPerPlayer(m) => Some(super::moved_per_player::toggle(m)),
            Self::EachObject(m) => Some(super::each_object::toggle(m)),
            _ => None,
        }
    }

    /// [`Self::compile_toggle`] for the rule-wide groups, whose wrong engine
    /// breaks a real card's compile too, and for the lanes listed after them.
    const fn rule_wide_toggle(self) -> Option<&'static str> {
        match self {
            Self::CrKeywords4(m) => super::cr_keywords_4::toggle(m),
            Self::CrKeywords7(m) => super::cr_keywords_7::toggle(m),
            Self::CrKeywords8(m) => super::cr_keywords_8::toggle(m),
            // The rule-wide "restricted mana carries no restriction" (CR 106.6)
            // breaks a real card's restricted unit the same way.
            Self::Cr2Tokens(super::cr2_tokens::M::RestrictionIgnored) => {
                Some("mana-restriction-ignored")
            }
            // "A reveal shows the first seat only" (CR 701.20a), for every real `REVEAL`.
            Self::Cr2Queries(super::cr2_queries::M::RevealToFirstSeat) => {
                Some("reveal-to-first-seat")
            }
            // The rule-wide "no emblem is made" (CR 114.1) breaks a real emblem the same way.
            Self::Cr2Tokens(super::cr2_tokens::M::EmblemNoneMade) => Some("emblem-none-made"),
            // The rule-wide populate mutants (CR 701.36a, 701.36b) break a real
            // populate the same way (`gx-compile::routine::populate`): nothing is
            // copied, or a blank token is made without looking for one to copy.
            Self::Cr2Tokens(super::cr2_tokens::M::PopulateNone) => Some("populate-none"),
            Self::Cr2Tokens(super::cr2_tokens::M::PopulateWithoutToken) => {
                Some("populate-without-token")
            }
            // The rule-wide attached-to filter mutant (`statics`, CR 301.5a,
            // 303.4b) breaks a real card's `Filter::AttachedTo` compile the
            // same way it breaks the card-table attached-to filter.
            Self::Statics(super::statics::M::AttachedFilterIgnored) => {
                Some("attached-to-filter-inverted")
            }
            // A real mana ability that uses the stack (CR 605.3b, 601.2g): the
            // 605.1a bit compiled clear, as for an ability that reads the library.
            Self::ManaBitIgnored => Some("mana-ability-on-stack"),
            Self::AbilityWithoutStack => Some("ability-without-stack"),
            // The search mutants (CR 701.23a, 701.23c, 701.23d) break a real search the same way.
            Self::Cr701Search(m) => super::cr_701_search::compile_toggle(m),
            // "A scry does nothing" (CR 701.22a) breaks a real scry the same way.
            Self::Cr701Scry(m) => super::cr_701_scry::compile_toggle(m),
            // "A choice made as the effect applies is not asked" (`flow`'s
            // `MayForced`, CR 608.2d) breaks a real search's split of the
            // found cards the same way (`gx-compile::routine::library`), and a
            // real "you may" choice of one card of a set gets its yes or no
            // back (`gx-compile::routine::flow`).
            Self::Flow(super::flow::M::MayForced) => Some("split-found-choice-skipped"),
            Self::OwnersControl(m) => Some(super::owners_control::toggle(m)),
            Self::AttachedHost(m) => super::attached_host::toggle(m),
            Self::TokensAsMade(m) => super::tokens_as_made::toggle(m),
            Self::EventObjectIf(m) => Some(super::event_object_if::toggle(m)),
            Self::HeldObject(m) => Some(super::held_object::toggle(m)),
            Self::BoundCount(_) | Self::EachObject(_) | Self::MovedPerPlayer(_) => {
                self.loop_toggle()
            }
            Self::DredgeCompile(m) => Some(super::dredge_compile::toggle(m)),
            Self::SpliceCompile(m) => Some(super::splice_compile::toggle(m)),
            // The rule-wide intervening "if" mutants (`flow`, CR 603.4,
            // 608.2a) break a real card's compile the way they break a
            // card-table word: the row test dropped, or the resolution test.
            Self::Flow(super::flow::M::InterveningOnResolveOnly) => {
                Some("intervening-on-resolve-only")
            }
            Self::Flow(super::flow::M::InterveningOnEventOnly) => Some("intervening-on-event-only"),
            // The rule-wide loyalty mutants (CR 606.2 to 606.6, 306.5b)
            // break a real planeswalker's compile the same way
            // (`gx-compile::routine::m1p_loyalty`, `gx-front::lower::lanes::
            // m1p_loyalty`).
            // The rule-wide "activate only if" mutant (CR 602.1b, 602.5) drops a
            // real card's activation condition (`gx-front::lower::lanes::m1_t2`).
            // A real card that copies a spell makes none (CR 707.10), as the card table's does.
            Self::Copies(super::copies::M::SpellCopyLost) => Some("spell-copy-lost"),
            Self::Cr60(m) => cr_60_toggle(m),
            // "If an opponent controls two or more" (CR 102.2; `gx-compile::routine::players`).
            Self::M1T3(super::m1_t3::M::OpponentsCountedTogether) => {
                Some("opponents-counted-together")
            }
            // The rule-wide colour mutants (CR 105.2, 105.2c, 202.2) change the
            // colours the compiler gives a real face (`gx-compile::layout`), as
            // their row hook does for a card-table face.
            Self::Cr2Layers(super::cr2_layers::M::FaceColoursDropped) => {
                Some("face-colours-dropped")
            }
            Self::Cr2Layers(super::cr2_layers::M::ColourlessIsWhite) => Some("colourless-is-white"),
            Self::Cr2Pwbattle(super::cr2_pwbattle::M::NoLoyaltyEntry) => {
                Some("printed-loyalty-dropped")
            }
            Self::Cr2Pwbattle(super::cr2_pwbattle::M::NoDefenseEntry) => {
                Some("printed-defense-dropped")
            }
            // M1P-6: the token-copy lane's wrong compiles; the rule-wide
            // "create N tokens creates one" (CR 701.7a) breaks a real token
            // copy's count the same way.
            Self::M1pCopytok(m) => Some(super::m1p_copytok::toggle(m)),
            // M1P-17: the delayed-return lane's wrong compiles.
            Self::M1pDelayed(m) => Some(super::m1p_delayed::toggle(m)),
            // M1P-19: the resolution-choice lane's wrong compiles.
            Self::M1pChoose(m) => Some(super::m1p_choose::toggle(m)),
            Self::M1pManaBundles(m) => Some(super::m1p_mana_bundles::toggle(m)),
            Self::M1pManaEach(m) => Some(super::m1p_mana_each::toggle(m)),
            Self::Tokens(super::tokens::M::CountIgnored) => Some("token-copy-made-once"),
            // "The next seat creates the tokens" (CR 111.2), for a real card's creation too.
            Self::Tokens(super::tokens::M::UnderNextSeat) => Some("tokens-under-the-next-seat"),
            // The rule-wide "until" mutants (CR 610.3, 610.3b) break a real
            // card's "exile ... until this leaves the battlefield" the same
            // way (`gx-compile::routine::until`): no return, or no guard.
            // The rule-wide delayed mutants (CR 603.7) break a real card's
            // "return it at the beginning of the next end step" the same way
            // (`gx-compile::routine::m1p_delayed`): no record, or the return
            // at once.
            Self::Cr2Delayed(m) if delayed_toggle(m).is_some() => delayed_toggle(m),
            Self::Cr2Queries(super::cr2_queries::M::LookAtFirstSeat) => Some("look-at-first-seat"),
            Self::Effects(super::effects::M::ReturnsEvenIfSourceGone) => {
                Some("until-exile-unguarded")
            }
            Self::Cr2Combat(m) => combat_toggle(m),
            _ => self.act_toggle(),
        }
    }
}

/// [`Mutation::rule_wide_toggle`] for the rule-wide activation and loyalty
/// mutants (CR 602.1b, 602.5, 606.2 to 606.6).
const fn cr_60_toggle(m: super::cr_60::M) -> Option<&'static str> {
    use super::cr_60::M;
    match m {
        M::RestrictionDropped => Some("activation-restriction-dropped"),
        M::OncePerTurnDropped => Some("once-per-turn-dropped"),
        M::LoyaltyCostDropped => Some("loyalty-cost-dropped"),
        M::LoyaltyRestrictionsDropped => Some("loyalty-restrictions-dropped"),
        M::LoyaltyNegativeFree => Some("loyalty-negative-free"),
        _ => None,
    }
}

/// The rule-wide combat mutants that also break a real card's compile: its block trigger (CR
/// 509.3a), and what must attack (CR 508.1d).
const fn combat_toggle(m: super::cr2_combat::M) -> Option<&'static str> {
    match m {
        super::cr2_combat::M::BlocksReadAsAttacks => Some("blocks-read-as-attacks"),
        super::cr2_combat::M::MustAttackAsCant => Some("must-attack-as-cant"),
        _ => None,
    }
}

/// The compile toggle of a delayed-trigger mutant that real cards obey too (CR 603.7, 610.3, 610.4).
const fn delayed_toggle(m: super::cr2_delayed::M) -> Option<&'static str> {
    use super::cr2_delayed::M;
    match m {
        M::DelayedNeverMade => Some("next-end-return-dropped"),
        M::DelayedRunsAtOnce => Some("next-end-returns-at-once"),
        M::DelayedFiresEveryTime => Some("delayed-fires-every-time"),
        // A real card's permanents that phased out phase in at the untap step (CR 610.4a).
        M::UntilNamedMissing | M::UntilPhaseNeverReturns | M::UntilPhaseInAtUntap => {
            Some("until-return-dropped")
        }
        M::UntilPhaseWhenAlreadyLeft => Some("until-exile-unguarded"),
        _ => None,
    }
}
