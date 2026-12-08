<script lang="ts">
  import { MediaQuery } from 'svelte/reactivity';
  import type { Offer, OfferState } from '$lib/api';
  import { check } from '$lib/icons';
  import Icon from './Icon.svelte';
  import Note from './Note.svelte';
  import QrCode from './QrCode.svelte';

  interface Props {
    offer: Offer;
    offerState: OfferState;
    /** The verification error when the claim failed. */
    failReason: string;
    /** When the offer expires, in milliseconds since the epoch. */
    expiresAt: number;
    submitting: boolean;
    onretry: () => void;
    onstartover: () => void;
  }

  let { offer, offerState, failReason, expiresAt, submitting, onretry, onstartover }: Props =
    $props();

  // A phone-sized screen probably is the phone that holds the wallet, so it gets the link. A
  // larger screen gets the QR code for a phone to scan. The tertiary button overrides the guess.
  const phoneSized = new MediaQuery('max-width: 639px');
  let chosen = $state<'qr' | 'link' | null>(null);
  const mode = $derived(chosen ?? (phoneSized.current ? 'link' : 'qr'));

  let now = $state(Date.now());
  let copied = $state<'' | 'done' | 'failed'>('');

  const remaining = $derived(Math.max(0, Math.ceil((expiresAt - now) / 1000)));
  const mmss = $derived(
    `${String(Math.floor(remaining / 60)).padStart(2, '0')}:${String(remaining % 60).padStart(2, '0')}`
  );

  // The countdown clock. It stops when the panel goes away.
  $effect(() => {
    const clock = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(clock);
  });

  async function copyOffer() {
    try {
      await navigator.clipboard.writeText(offer.offer_uri);
      copied = 'done';
    } catch {
      copied = 'failed';
    }
    setTimeout(() => (copied = ''), 2500);
  }
</script>

{#snippet expiry()}
  <!-- Outside the live region: it changes every second. -->
  <p class="text-muted mt-3 text-[15px]">
    Works once. Expires in <b class="text-ink font-mono font-semibold">{mmss}</b>
  </p>
{/snippet}

{#if offerState === 'offered' && mode === 'qr'}
  <div class="qr-slot"><QrCode value={offer.offer_uri} /></div>
  {@render expiry()}
{:else if offerState === 'offered'}
  {@render expiry()}
{:else if offerState === 'scanned'}
  <div class="seal wait" aria-hidden="true"><span></span></div>
  <p class="text-muted mt-3">Waiting for the wallet to request the badge.</p>
{:else if offerState === 'issued'}
  <div class="seal done"><Icon svg={check} size={48} /></div>
{:else if offerState === 'failed'}
  <Note tone="refused" class="mt-5 w-full">
    <code class="font-mono text-[13px] break-words whitespace-pre-wrap"
      >{failReason || 'The reissuer gave no reason.'}</code
    >
  </Note>
{/if}

<div class="mt-4 flex w-full flex-col gap-2.5">
  {#if offerState === 'offered'}
    {#if mode === 'link'}
      <a class="btn primary" href={offer.offer_uri}>Open in a wallet on this device</a>
    {/if}
    <button class="btn secondary" onclick={copyOffer}>
      {copied === 'done' ? 'Copied' : copied === 'failed' ? 'Copy failed' : 'Copy the offer link'}
    </button>
    {#if mode === 'qr'}
      <a class="btn tertiary" href={offer.offer_uri} onclick={() => (chosen = 'link')}>
        Open a wallet on this device
      </a>
    {:else}
      <button class="btn tertiary" onclick={() => (chosen = 'qr')}>Show the QR code</button>
    {/if}
  {:else if offerState === 'failed' || offerState === 'expired'}
    <button class="btn primary" onclick={onretry} disabled={submitting}>
      {submitting ? 'Verifying…' : 'Create a new offer for this badge'}
    </button>
    <button class="btn secondary" onclick={onstartover}>Start over</button>
  {:else if offerState === 'issued'}
    <button class="btn secondary" onclick={onstartover}>Reissue another badge</button>
  {/if}
</div>

<style>
  /* As large as the viewport allows without a scroll. 596px is the height of everything else in
     the tallest offered state: header, steps, title, expiry, buttons and a two-line warning. */
  .qr-slot {
    --qr-size: clamp(184px, calc(100dvh - 596px), 280px);
    display: contents;
  }
  .qr-slot :global(.qr) {
    margin-top: 16px;
  }
  .seal {
    display: grid;
    place-items: center;
    width: 88px;
    height: 88px;
    margin-top: 20px;
    border-radius: 50%;
  }
  .done {
    background: var(--color-ink);
    color: #fff;
  }
  .wait {
    border: 3px solid var(--color-rule);
  }
  .wait span {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--color-rule);
  }
</style>
