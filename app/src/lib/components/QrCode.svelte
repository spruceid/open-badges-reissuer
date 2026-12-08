<script lang="ts">
  import QRCode from 'qrcode';

  let { value }: { value: string } = $props();

  const svg = $derived(
    QRCode.toString(value, { type: 'svg', margin: 0, color: { dark: '#0c0a09', light: '#ffffff' } })
  );
</script>

<!-- The box is square before the code exists, so the layout does not move. -->
<div role="img" aria-label="Credential offer QR code" class="qr">
  {#await svg then markup}
    <!-- The SVG comes from the qrcode library, not from user input. -->
    {@html markup}
  {/await}
</div>

<style>
  .qr {
    width: var(--qr-size, 260px);
    max-width: 100%;
    aspect-ratio: 1;
    padding: 12px;
    border: 1px solid var(--color-rule);
    border-radius: 8px;
    background: #fff;
  }
  .qr :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
