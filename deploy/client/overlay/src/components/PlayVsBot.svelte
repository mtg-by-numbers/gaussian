<!-- Modified for gaussian (deploy/client/overlay): a server that lists its offer in
     GET /api/capabilities (`offer`: formats, seat counts, mulligan allowance, and
     whether a pod takes the player's deck) gets only those choices, and a pod
     deck picker when it takes one. Without `offer` nothing changes. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiError, checkDeck, createGame, fetchBotPolicies, fetchCapabilities, fetchDecks, type DeckInfo } from '../lib/api';
  import { withBase } from '../lib/basepath';
  import type { BotPolicyInfo, DeckReport, PairedBotChoice } from '../protocol';
  import DeckReportPanel from './DeckReportPanel.svelte';
  import { VS_BOT_FORMATS, VS_BOT_MULLIGANS, VS_BOT_SEATS, deckLabel, deckTextTooLong, startPlayVsBot, type VsBotFormat, type VsBotMulligans, type VsBotSeats } from '../lib/playvsbot';

  // The landing-page entry point that sits the player down against bots: a
  // duel, or (Commander only) a pod of three or four seats, one of them yours.
  // Deck ids come only from the server catalogue; empty values deliberately
  // stay the original random-assignment path. A pasted decklist replaces the
  // player's pool pick; the server alone judges it. The opponent picker lists
  // the server's offered policies for the chosen format; empty keeps its default.
  // A constant: eslint refuses a string literal inside the attribute's mustache.
  const DECK_TEXT_PLACEHOLDER = 'Commander\n1 Your Commander\n\n1 A Card Name\n...';
  let format: VsBotFormat = $state('constructed');
  let humanDeck = $state('');
  let botDeck = $state('');
  let deckText = $state('');
  let botPolicy = $state('');
  let policies = $state<BotPolicyInfo[]>([]);
  let defaultPolicy = $state('');
  let pairedBot = $state('');
  let pairedBots = $state<PairedBotChoice[]>([]);
  let mulligans: VsBotMulligans = $state(6);
  // What the server says it plays (capabilities.offer); null offers everything.
  type Offer = { formats?: string[]; seats?: number[]; mulligans?: number; pod_decks?: boolean };
  let offer = $state<Offer | null>(null);
  const formats = $derived(VS_BOT_FORMATS.filter((f) => !offer?.formats || offer.formats.includes(f.value)));
  const seatCounts = $derived(VS_BOT_SEATS.filter((n) => !offer?.seats || offer.seats.includes(n)));
  const podDecks = $derived(offer?.pod_decks === true);
  let seats: VsBotSeats = $state(2);
  let decks = $state<DeckInfo[]>([]);
  let loadingDecks = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let report = $state<DeckReport | null>(null);
  let substitute = $state(false);
  let checking = $state(false);
  // Each check, and each change that makes the shown report stale, takes a new
  // number. Only an answer still holding the latest one is applied.
  let latestCheck = 0;

  // dropReport forgets the report and the consent given for it, and retires any
  // answer still on its way: the list or the format changed, or a check failed.
  function dropReport() {
    latestCheck++;
    report = null;
    substitute = false;
    checking = false;
  }

  // showReport shows the server's report. The consent box is offered only for
  // unsupported cards, so a report without any also withdraws the consent.
  function showReport(next: DeckReport) {
    report = next;
    if (next.unsupported.length === 0) substitute = false;
  }

  // runCheck posts the pasted list to the server's deck check and shows its
  // report verbatim. The server judges everything; this only sends the text,
  // the panel's format and the consent. A failed check shows the server's
  // message in the error line and clears the panel.
  async function runCheck() {
    const text = deckText.trim();
    if (text === '') return;
    const mine = ++latestCheck;
    checking = true;
    error = null;
    try {
      const next = await checkDeck(text, format, substitute);
      if (mine !== latestCheck) return;
      showReport(next);
      checking = false;
    } catch (e) {
      if (mine !== latestCheck) return;
      error = e instanceof Error ? e.message : String(e);
      dropReport();
    }
  }

  // Ticking or unticking the consent re-posts the check, so the panel shows
  // the server's new answer — either the swaps or the server's own refusal.
  // This is the checkbox's setter, not an effect: nothing else may re-post.
  function setConsent(consent: boolean) {
    substitute = consent;
    void runCheck();
  }
  const formatDecks = $derived(decks.filter((d) => d.format === format));
  const formatPolicies = $derived(policies.filter((p) => p.formats.includes(format)));
  const defaultLabel = $derived(policies.find((p) => p.name === defaultPolicy)?.label ?? defaultPolicy);
  const chosenPolicy = $derived(policies.find((p) => p.name === (botPolicy || defaultPolicy)));
  const formatPairedBots = $derived(pairedBots.filter((b) => !b.formats?.length || b.formats.includes(format)));

  onMount(() => {
    void loadDecks();
    void loadPolicies();
    void fetchCapabilities()
      .then((c) => {
        pairedBots = c.paired_bots ?? [];
        const o = (c as { offer?: Offer }).offer;
        if (!o) return;
        offer = o;
        const f = formats[0]?.value;
        if (f && f !== format) chooseFormat(f);
        if (seatCounts.length > 0 && !seatCounts.includes(seats)) seats = seatCounts[0];
      })
      .catch(() => {});
  });

  // A failed fetch leaves the picker at the server default: the game still
  // starts with the server's own policy.
  async function loadPolicies() {
    try {
      const list = await fetchBotPolicies();
      policies = list.policies;
      defaultPolicy = list.default;
    } catch {
      policies = [];
    }
  }

  function policyLabel(p: BotPolicyInfo): string {
    return p.tier && p.tier !== 'production' ? `${p.label} (${p.tier})` : p.label;
  }

  async function loadDecks() {
    try {
      decks = await fetchDecks();
    } catch (e) {
      error = e instanceof Error ? `Could not load decks: ${e.message}` : String(e);
    } finally {
      loadingDecks = false;
    }
  }

  function chooseFormat(next: VsBotFormat) {
    dropReport();
    format = next;
    seats = next === 'commander' ? 4 : 2;
    humanDeck = '';
    botDeck = '';
    if (botPolicy && !formatPolicies.some((p) => p.name === botPolicy)) botPolicy = '';
    if (pairedBot !== 'off' && !formatPairedBots.some((b) => b.name === pairedBot)) pairedBot = '';
  }

  // A pod on a server that takes the player's deck: the chosen deck id (or the
  // pasted list) rides along; the mulligan allowance is the server's own.
  async function startOffered(): Promise<string> {
    const text = deckText.trim();
    const g = await createGame({
      format,
      seats,
      humans: 1,
      ...(!text && humanDeck ? { human_deck: humanDeck } : {}),
      ...(botPolicy ? { bot_policy: botPolicy } : {}),
      ...(offer?.mulligans === undefined ? { mulligans } : {}),
      ...(text ? { decks: [{ seat: 0, text, ...(substitute ? { substitute: true } : {}) }] } : {}),
    });
    return withBase(g.join);
  }

  async function start() {
    if (deckTextTooLong(deckText)) {
      error = 'That list is too long to send.';
      return;
    }
    busy = true;
    error = null;
    const asked = latestCheck;
    try {
      const join = podDecks && seats > 2 ? await startOffered() : await startPlayVsBot(format, humanDeck, botDeck, mulligans, botPolicy, pairedBot, seats, deckText, substitute);
      window.location.href = join;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      // A refused deck carries the server's report: show it in the same
      // panel the check uses, keeping the server's message in the error line —
      // unless the list, format or consent has changed since Start was pressed.
      // It then outranks a check that was already in flight.
      if (e instanceof ApiError && e.deck && asked === latestCheck) {
        latestCheck++;
        checking = false;
        showReport(e.deck);
      }
      busy = false;
    }
  }
</script>

<div class="playvsbot" data-testid="playvsbot">
  <h2>Play vs bots</h2>
  <p class="hint">
    {seats === 2 ? 'Two seats: you and one bot.' : `${seats} seats: you and ${seats - 1} bots.`} Choose the matchup, or leave a seat random. The match replays
    from its seed.
  </p>
  <div class="formats" role="radiogroup" aria-label="format">
    {#each formats as f (f.value)}
      <label class="format">
        <input type="radio" name="vsbot-format" value={f.value} checked={format === f.value} onchange={() => chooseFormat(f.value)} />
        <span>{f.label}</span>
      </label>
    {/each}
  </div>
  {#if format === 'commander'}
    <label class="mulligans">
      <span>Seats</span>
      <select aria-label="Seats" bind:value={seats} data-testid="seats">
        {#each seatCounts as n (n)}
          <option value={n}>{n}</option>
        {/each}
      </select>
    </label>
  {/if}
  {#if offer?.mulligans !== undefined}
    <p class="hint" data-testid="mulligans-fixed">Mulligans: {offer.mulligans}, set by the server.</p>
  {:else}
  <label class="mulligans">
    <span>Mulligans</span>
    <select aria-label="Mulligans" bind:value={mulligans} data-testid="mulligans">
      {#each VS_BOT_MULLIGANS as n (n)}
        <option value={n}>{n}</option>
      {/each}
    </select>
    <span class="mulligan-hint">each redraw adds one card you put on the bottom</span>
  </label>
  {/if}
  <div class="pickers" aria-busy={loadingDecks}>
    {#if seats === 2}
      <label class="picker">
        <span>Your deck</span>
        <select aria-label="Your deck" bind:value={humanDeck} disabled={deckText.trim() !== ''} data-testid="human-deck">
          <option value="">Random</option>
          {#each formatDecks as d (d.id)}
            <option value={d.id} disabled={!!d.refused}>{deckLabel(d)}</option>
          {/each}
        </select>
      </label>
      <label class="picker">
        <span>Bot deck</span>
        <select aria-label="Bot deck" bind:value={botDeck} data-testid="bot-deck">
          <option value="">Random</option>
          {#each formatDecks as d (d.id)}
            <option value={d.id} disabled={!!d.refused}>{deckLabel(d)}</option>
          {/each}
        </select>
      </label>
    {:else if podDecks}
      <label class="picker">
        <span>Your deck</span>
        <select aria-label="Your deck" bind:value={humanDeck} disabled={deckText.trim() !== ''} data-testid="human-deck">
          <option value="">Random</option>
          {#each formatDecks as d (d.id)}
            <option value={d.id} disabled={!!d.refused}>{deckLabel(d)}</option>
          {/each}
        </select>
      </label>
      <p class="hint">The bots' decks are dealt by the server.</p>
    {:else}
      <p class="hint">Pod decks are dealt from the server's Commander pool.</p>
    {/if}
    <label class="picker">
      <span>Paste your deck</span>
      <textarea
        aria-label="Paste your deck"
        rows="12"
        placeholder={DECK_TEXT_PLACEHOLDER}
        bind:value={deckText}
        oninput={dropReport}
        data-testid="deck-text"
      ></textarea>
    </label>
    <button type="button" class="check" onclick={() => void runCheck()} disabled={deckText.trim() === '' || checking} data-testid="deck-check">
      {checking ? 'Checking…' : 'Check deck'}
    </button>
    <DeckReportPanel {report} bind:substitute={() => substitute, setConsent} />
    <label class="picker">
      <span>Bot</span>
      <select aria-label="Bot" bind:value={botPolicy} data-testid="bot-policy">
        <option value="">{defaultLabel ? `Server default (${defaultLabel})` : 'Server default'}</option>
        {#each formatPolicies as p (p.name)}
          <option value={p.name}>{policyLabel(p)}</option>
        {/each}
      </select>
      {#if chosenPolicy?.description}<span class="policy-hint">{chosenPolicy.description}</span>{/if}
    </label>
    {#if formatPairedBots.length > 0}
      <label class="picker">
        <span>Paired bot</span>
        <select aria-label="Paired bot" bind:value={pairedBot} data-testid="paired-bot">
          <option value="">Server default: {pairedBots[0].label}</option>
          {#each formatPairedBots.filter((b) => b.name !== pairedBots[0].name) as b (b.name)}
            <option value={b.name}>{b.label}</option>
          {/each}
          <option value="off">None</option>
        </select>
        <span class="policy-hint">Shows you what its search makes of your decisions, if you turn it on in the game.</span>
      </label>
    {/if}
  </div>
  <button type="button" onclick={start} disabled={busy}>
    {busy ? 'Starting…' : 'Start game'}
  </button>
  {#if error}<p class="error">{error}</p>{/if}
</div>

<style>
  .playvsbot {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-4);
    border: 1px solid var(--edge-inst);
    border-radius: var(--radius);
    background: var(--instrument);
    color: var(--ink-inst);
    max-width: 32rem;
    flex: none;
  }
  h2 {
    margin: 0;
    font-size: var(--t-16);
    font-weight: 600;
  }
  .hint {
    margin: 0;
    font-size: var(--t-12);
    color: var(--ink-dim);
  }
  .formats {
    display: flex;
    gap: var(--sp-3);
  }
  .mulligans {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--t-12);
    color: var(--ink-dim);
  }
  .mulligans select {
    width: auto;
    padding: var(--sp-1) var(--sp-2);
    border: 1px solid var(--edge-inst);
    border-radius: var(--radius);
    background: var(--instrument-raised);
    color: var(--ink-inst);
    font: var(--t-14) var(--font-ui);
  }
  .mulligan-hint {
    color: var(--ink-dim);
  }
  .format {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    font-size: var(--t-14);
  }
  .pickers {
    display: grid;
    gap: var(--sp-2);
  }
  .picker {
    display: grid;
    gap: var(--sp-1);
    font-size: var(--t-12);
    color: var(--ink-dim);
  }
  .policy-hint {
    color: var(--ink-dim);
  }
  select,
  textarea {
    width: 100%;
    padding: var(--sp-2);
    border: 1px solid var(--edge-inst);
    border-radius: var(--radius);
    background: var(--instrument-raised);
    color: var(--ink-inst);
    font: var(--t-14) var(--font-ui);
  }
  button {
    align-self: flex-start;
    padding: var(--sp-2) var(--sp-3);
    border: 1px solid var(--edge-inst);
    border-radius: var(--radius);
    background: var(--felt);
    color: var(--ink);
    font-size: var(--t-14);
    cursor: pointer;
  }
  textarea {
    box-sizing: border-box;
    resize: vertical;
  }
  button:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .error {
    margin: 0;
    font-size: var(--t-12);
    color: var(--danger);
    white-space: pre-wrap;
  }
</style>
