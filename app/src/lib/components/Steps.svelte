<script lang="ts">
  import { check } from '$lib/icons';
  import Icon from './Icon.svelte';

  const LABELS = ['Paste', 'Scan', 'Done'];

  /** The current step, from 1. */
  let { step }: { step: number } = $props();
</script>

<ol class="steps" aria-label="Progress">
  {#each LABELS as label, i (label)}
    {@const n = i + 1}
    <li
      class={[n < step && 'done', n === step && 'now']}
      aria-current={n === step ? 'step' : undefined}
    >
      <span class="n" aria-hidden="true">
        {#if n < step}<Icon svg={check} size={16} />{:else}{n}{/if}
      </span>
      {label}
      {#if n < step}<span class="sr-only">, finished</span>{/if}
    </li>
  {/each}
</ol>

<style>
  .steps {
    display: flex;
    gap: 8px;
    width: 100%;
    margin-bottom: 16px;
  }
  li {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding-top: 12px;
    border-top: 3px solid var(--color-rule);
    color: var(--color-muted);
  }
  .done,
  .now {
    border-color: var(--color-ink);
    color: var(--color-ink);
  }
  .now {
    font-weight: 600;
  }
  .n {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border: 1.5px solid currentColor;
    border-radius: 50%;
    font-size: 13px;
  }
  .done .n,
  .now .n {
    border-color: var(--color-ink);
    background: var(--color-ink);
    color: #fff;
  }
</style>
