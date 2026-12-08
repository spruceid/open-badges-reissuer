<script lang="ts">
  /** An SVG from `$lib/icons`. It takes the color of the text around it. */
  let { svg, size = 20 }: { svg: string; size?: number } = $props();
</script>

<!-- The SVG is a file in this repo, not user input. -->
<span class="icon" style:--size="{size}px" aria-hidden="true">{@html svg}</span>

<style>
  .icon {
    display: inline-grid;
    flex: none;
    width: var(--size);
    height: var(--size);
  }
  .icon :global(svg) {
    width: 100%;
    height: 100%;
    fill: currentColor;
  }
</style>
