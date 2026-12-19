<script lang="ts">
  import { onMount } from 'svelte';
  import { call, errorOf } from '../lib/api';
  import type { AppError, FileDiff } from '../lib/models';
  import CodePreview from './CodePreview.svelte';
  import ErrorMessage from './ErrorMessage.svelte';
  let { oid = null }: { oid?: string | null } = $props();
  let files = $state<FileDiff[]>([]);
  let error = $state<AppError | null>(null);
  let loading = $state(true);
  let expanded = $state<boolean[]>([]);
  onMount(async () => {
    try {
      files = await call('get_diffs', { oid });
      expanded = files.map(() => files.length === 1);
    } catch (e) {
      error = errorOf(e);
    } finally {
      loading = false;
    }
  });
</script>

<ErrorMessage {error} />
{#if loading}<p class="muted" role="status">
    Loading changes…
  </p>{:else if !files.length}<div class="empty">
    <h3>No pending changes</h3>
    <p>Your working folder matches the last commit.</p>
  </div>{/if}
{#each files as file, i}<details class="file-diff" bind:open={expanded[i]}>
    <summary
      >{file.path}{#if file.binary}<span class="badge">Binary</span
        >{/if}</summary
    >
    {#if file.binary}<p class="muted">
        Binary file · no text preview
      </p>{:else if expanded[i]}<CodePreview
        path={file.path}
        text={file.patch}
        patch
      />{/if}
    {#if file.truncated}<p class="muted">
        Preview limited to 64 KiB. Open your Git client for the full diff.
      </p>{/if}
  </details>{/each}
{#if files.length === 200}<p class="muted">Showing the first 200 files.</p>{/if}
