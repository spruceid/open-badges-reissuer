<script lang="ts">
  import type { Config } from '$lib/api';
  import { expandMore } from '$lib/icons';
  import type { TrustList } from '$lib/trust.svelte';
  import Icon from './Icon.svelte';

  let { config, trust }: { config: Config; trust: TrustList } = $props();

  // The operator's list wins: the reissuer ignores this browser's list when it is set.
  const count = $derived(config.locked ? config.trusted_issuers.length : trust.dids.length);
</script>

<details class="trusted">
  <summary>
    <span>
      Trusted issuers:
      <span class="text-muted">
        {#if count}
          {count} {count === 1 ? 'DID' : 'DIDs'}
        {:else}
          none, any issuer is accepted
        {/if}
      </span>
    </span>
    <span class="action">
      {config.locked ? 'Show' : 'Edit'}
      <span class="chevron"><Icon svg={expandMore} /></span>
    </span>
  </summary>

  <div class="flex flex-col gap-2 pt-3">
    {#if config.locked}
      <p class="text-muted text-sm">
        The server operator set this list with <code class="font-mono">TRUSTED_ISSUERS</code>.
      </p>
      <ul class="flex flex-col gap-1 font-mono text-[13px] break-all">
        {#each config.trusted_issuers as did (did)}
          <li>{did}</li>
        {/each}
      </ul>
    {:else}
      <label for="trusted" class="text-muted text-sm">
        One issuer DID on each line. This browser keeps the list.
      </label>
      <textarea
        id="trusted"
        rows="3"
        spellcheck="false"
        placeholder="did:web:issuer.example"
        class="field"
        bind:value={trust.text}
        onchange={() => trust.save()}
      ></textarea>
    {/if}
  </div>
</details>

<style>
  .trusted {
    width: 100%;
    margin-top: 20px;
    padding-top: 16px;
    border-top: 1px solid var(--color-rule);
    font-size: 15px;
  }
  summary {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    cursor: pointer;
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  .action {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 4px;
    font-weight: 600;
    text-decoration: underline;
  }
  .chevron {
    display: inline-grid;
  }
  .trusted[open] .chevron {
    transform: rotate(180deg);
  }
</style>
