<script lang="ts">
  import '../app.css';

  let { children } = $props();
</script>

<svelte:head>
  <title>Open Badges Reissuer</title>
</svelte:head>

<div class="text-ink min-h-dvh px-4 pb-6 font-sans text-base/normal">
  <header class="py-4 text-center">
    <h1 class="text-lg font-bold">Open Badges Reissuer</h1>
    <p class="text-muted text-[15px]">Open Badges 3.0 in, OpenID4VCI out</p>
  </header>

  <main>
    {@render children()}
  </main>
</div>
