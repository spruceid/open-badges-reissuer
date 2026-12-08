<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { ClassValue } from 'svelte/elements';
  import { check, error, warning } from '$lib/icons';
  import Icon from './Icon.svelte';

  interface Props {
    tone: 'ok' | 'warn' | 'refused';
    role?: 'status' | 'alert';
    class?: ClassValue;
    children: Snippet;
  }

  let { tone, role, class: className, children }: Props = $props();
  const icons = { ok: check, warn: warning, refused: error };
</script>

<div {role} class={['note', tone, className]}>
  <span class="mt-px"><Icon svg={icons[tone]} /></span>
  <div class="min-w-0 flex-1">{@render children()}</div>
</div>

<style>
  .note {
    display: flex;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 8px;
    font-size: 15px;
    text-align: left;
  }
  .ok {
    background: var(--color-ok-tint);
    color: var(--color-ok);
  }
  .warn {
    background: var(--color-warn-tint);
    color: var(--color-warn);
  }
  .refused {
    background: var(--color-refused-tint);
    color: var(--color-refused);
  }
</style>
