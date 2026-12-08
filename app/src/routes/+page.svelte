<script lang="ts">
  import {
    createOffer,
    readOfferState,
    POLL_MS,
    type Failure,
    type Offer,
    type OfferState,
  } from '$lib/api';
  import { summarize, type BadgeSummary } from '$lib/badge';
  import OfferPanel from '$lib/components/OfferPanel.svelte';
  import OfferWarnings from '$lib/components/OfferWarnings.svelte';
  import PasteForm from '$lib/components/PasteForm.svelte';
  import Steps from '$lib/components/Steps.svelte';
  import TrustedIssuers from '$lib/components/TrustedIssuers.svelte';
  import { TrustList } from '$lib/trust.svelte';
  import type { PageProps } from './$types';

  /** A claim takes seconds. After this, the wallet probably stopped on an error. */
  const STALL_MS = 60_000;

  const TITLES: Record<OfferState, string> = {
    offered: 'Add the badge to your wallet',
    scanned: 'Wallet connected',
    issued: 'Badge issued',
    failed: 'The reissuer refused the badge',
    expired: 'The offer expired',
  };

  let { data }: PageProps = $props();
  const config = $derived(data.config);
  const trust = new TrustList();

  let badge = $state('');
  let submitting = $state(false);
  let error = $state<Failure | null>(null);
  let offer = $state<Offer | null>(null);
  let offerState = $state<OfferState>('offered');
  /** The verification error when the claim failed. */
  let failReason = $state('');
  let pollFailing = $state(false);
  let stalled = $state(false);
  /** The badge as it was when the offer was created. */
  let record = $state<BadgeSummary>({});
  let expiresAt = $state(0);
  let titleEl = $state<HTMLElement>();

  const step = $derived(!offer ? 1 : offerState === 'issued' ? 3 : 2);

  // Effects do not run during server rendering, where localStorage does not exist.
  $effect(() => {
    trust.load();
  });

  /** Verifies `badge` and replaces the current offer. On failure, the form shows the error. */
  async function submit() {
    error = null;
    submitting = true;
    const result = await createOffer(badge, config.locked ? [] : trust.dids);
    submitting = false;
    if ('failure' in result) {
      error = result.failure;
      offer = null;
      return;
    }
    offerState = 'offered';
    failReason = '';
    record = summarize(badge);
    expiresAt = Date.now() + result.offer.expires_in * 1000;
    offer = result.offer;
  }

  /** Back to step 1. The badge stays in the form. */
  function startOver() {
    offer = null;
    error = null;
  }

  // Moves focus to the title when an offer appears, so a screen reader reads the new state.
  $effect(() => {
    if (offer) titleEl?.focus();
  });

  // Polls the offer state until it is final. The effect reads `offer` only, so it starts again
  // for each new offer and its cleanup stops the previous loop.
  $effect(() => {
    if (!offer) return;
    const id = offer.id;
    let timer: ReturnType<typeof setTimeout>;
    let stopped = false;
    let scannedAt: number | undefined;
    pollFailing = false;
    stalled = false;

    const poll = async () => {
      try {
        const next = await readOfferState(id);
        if (stopped) return;
        offerState = next.state;
        failReason = next.reason;
        pollFailing = false;
      } catch {
        // Keep the state and try again. The offer expires on the server in any case.
        if (stopped) return;
        pollFailing = true;
      }
      if (offerState === 'scanned') {
        scannedAt ??= Date.now();
        stalled = Date.now() - scannedAt > STALL_MS;
      }
      if (!stopped && (offerState === 'offered' || offerState === 'scanned')) {
        timer = setTimeout(poll, POLL_MS);
      }
    };
    timer = setTimeout(poll, POLL_MS);

    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  });
</script>

<section class="card" aria-labelledby="title">
  <Steps {step} />

  <!-- The live region: each state replaces the title and the line under it. -->
  <div role="status" class="text-center">
    <h2 id="title" tabindex="-1" bind:this={titleEl} class="title">
      {offer ? TITLES[offerState] : (error?.title ?? 'Paste a badge')}
    </h2>
    <p class="sub">
      {#if offer}
        <b class="text-ink font-semibold">{record.name ?? 'No name stated'}</b>
        · {record.issuerName ?? 'No issuer name'}
      {:else if submitting}
        Verifying the badge…
      {:else if error}
        Fix the badge and try again.
      {:else}
        A signed Open Badges 3.0 credential.
      {/if}
    </p>
  </div>

  {#if offer}
    <OfferPanel
      {offer}
      {offerState}
      {failReason}
      {expiresAt}
      {submitting}
      onretry={submit}
      onstartover={startOver}
    />
    <OfferWarnings {offer} {offerState} {stalled} {pollFailing} locked={config.locked} {trust} />
  {:else}
    <PasteForm
      bind:badge
      {error}
      {submitting}
      onsubmit={submit}
      onfileload={() => (error = null)}
    />
    <TrustedIssuers {config} {trust} />
  {/if}
</section>

<style>
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
    max-width: 520px;
    margin: 0 auto;
    padding: 28px 20px;
    border: 1px solid var(--color-rule);
    border-radius: 12px;
    background: var(--color-card);
  }
  @media (min-width: 640px) {
    .card {
      padding: 32px 44px;
    }
  }

  .title {
    font-size: 28px;
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.01em;
    text-wrap: balance;
    outline: none;
  }
  .sub {
    margin-top: 6px;
    color: var(--color-muted);
    font-size: 16px;
    text-wrap: pretty;
  }
</style>
