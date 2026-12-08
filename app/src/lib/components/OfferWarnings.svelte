<script lang="ts">
  import { POLL_MS, type Offer, type OfferState } from '$lib/api';
  import type { TrustList } from '$lib/trust.svelte';
  import Note from './Note.svelte';

  interface Props {
    offer: Offer;
    offerState: OfferState;
    /** True when the wallet scanned the code and no result came for a minute. */
    stalled: boolean;
    /** True while the state endpoint does not answer. Polling continues. */
    pollFailing: boolean;
    /** True when the operator set the trust list, so this browser cannot change it. */
    locked: boolean;
    trust: TrustList;
  }

  let { offer, offerState, stalled, pollFailing, locked, trust }: Props = $props();

  const stalledNow = $derived(stalled && offerState === 'scanned');
  const any = $derived(
    stalledNow || pollFailing || !offer.issuer_checked || offer.status_warnings.length > 0
  );
</script>

{#if any}
  <Note tone="warn" class="mt-4 w-full">
    <ul class="flex flex-col gap-1">
      {#if stalledNow}
        <li>No result after a minute. Check the wallet for an error.</li>
      {/if}
      {#if pollFailing}
        <li>The app cannot read the offer state. It tries again every {POLL_MS / 1000} s.</li>
      {/if}
      {#if !offer.issuer_checked}
        <li>
          No trust list is set. Any issuer is accepted.
          {#if trust.dids.includes(offer.issuer)}
            <b>This browser now trusts this issuer.</b>
          {:else if !locked}
            <button class="link" onclick={() => trust.add(offer.issuer)}>Trust this issuer</button>
          {/if}
        </li>
      {/if}
      {#if offer.status_warnings.length}
        <li>Revocation not checked: {offer.status_warnings.join('; ')}</li>
      {/if}
    </ul>
  </Note>
{/if}

<style>
  .link {
    font-weight: 600;
    text-decoration: underline;
    cursor: pointer;
  }
</style>
