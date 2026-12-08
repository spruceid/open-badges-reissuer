<script lang="ts">
  import type { Failure } from '$lib/api';
  import { uploadFile } from '$lib/icons';
  import Icon from './Icon.svelte';
  import Note from './Note.svelte';

  /** A badge is a few kilobytes. A larger file is probably the wrong file. */
  const MAX_FILE_BYTES = 1_000_000;

  interface Props {
    badge: string;
    error: Failure | null;
    submitting: boolean;
    onsubmit: () => void;
    /** Called when a file replaces the badge, so the page can clear the last error. */
    onfileload: () => void;
  }

  let { badge = $bindable(), error, submitting, onsubmit, onfileload }: Props = $props();

  /** The last uploaded file, and the parse error when its text is not JSON. */
  let loaded = $state<{ name: string; error?: string } | null>(null);

  /** Puts the text of a .json or .txt file in the form and checks that it is JSON. */
  async function loadFile(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    // Without this, picking the same file again fires no change event.
    event.currentTarget.value = '';
    if (!file) return;
    onfileload();
    if (file.size > MAX_FILE_BYTES) {
      loaded = { name: file.name, error: 'The file is larger than 1 MB.' };
      return;
    }
    badge = await file.text();
    try {
      JSON.parse(badge);
      loaded = { name: file.name };
    } catch (e) {
      loaded = { name: file.name, error: (e as Error).message };
    }
  }
</script>

<form
  class="mt-6 flex w-full flex-col gap-3"
  onsubmit={(event) => {
    event.preventDefault();
    onsubmit();
  }}
>
  <label for="badge" class="sr-only">Badge JSON</label>
  <textarea
    id="badge"
    required
    spellcheck="false"
    rows="14"
    placeholder={'{"@context": [...], "type": ["VerifiableCredential", "OpenBadgeCredential"], ...}'}
    class="field"
    bind:value={badge}
    oninput={() => (loaded = null)}
  ></textarea>

  <div class="flex items-center justify-between gap-3 text-[15px]">
    <span class="text-muted">Or use a .json or .txt file.</span>
    <label class="btn secondary small">
      <Icon svg={uploadFile} />
      Choose a file
      <input
        type="file"
        accept=".json,.txt,application/json,text/plain"
        class="sr-only"
        onchange={loadFile}
      />
    </label>
  </div>

  {#if loaded && !loaded.error}
    <Note tone="ok" role="status">
      <b class="font-semibold break-all">{loaded.name}</b> is valid JSON.
    </Note>
  {:else if loaded}
    <Note tone="refused" role="alert">
      <p><b class="font-semibold break-all">{loaded.name}</b> is not valid JSON.</p>
      <code class="mt-1 block font-mono text-[13px] break-words whitespace-pre-wrap"
        >{loaded.error}</code
      >
    </Note>
  {/if}

  {#if error?.detail}
    <Note tone="refused" role="alert">
      <code class="font-mono text-[13px] break-words whitespace-pre-wrap">{error.detail}</code>
    </Note>
  {/if}

  <button class="btn primary mt-1" disabled={submitting}>
    {submitting ? 'Verifying…' : 'Verify and create offer'}
  </button>
</form>
