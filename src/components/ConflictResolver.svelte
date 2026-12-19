<script lang="ts">
  import { onMount } from 'svelte';
  import { call, errorOf } from '../lib/api';
  import type { RecoveryStatus, AppError, StatusSnapshot } from '../lib/models';
  import ErrorMessage from './ErrorMessage.svelte';
  import CodePreview from './CodePreview.svelte';
  let {
    oncomplete,
    progress,
  }: { oncomplete: (s: StatusSnapshot) => void; progress?: string } = $props();
  let info = $state<RecoveryStatus | null>(null);
  let loading = $state(true);
  let error = $state<AppError | null>(null);
  let manual = $state(false);
  const steps: Record<string, string> = {
    backup: 'Backing up local files',
    ignoreCommit: 'Saving ignore rules',
    stash: 'Saving local changes',
    fetch: 'Fetching cloud changes',
    integrate: 'Integrating changes',
    retryIntegrate: 'Integrating new changes',
    apply: 'Restoring local changes',
    commit: 'Committing changes',
    push: 'Uploading commits',
    verify: 'Verifying upload',
    cleanup: 'Finishing sync',
  };
  onMount(() => {
    void read();
  });
  async function read(failure: AppError | null = null) {
    info = null;
    error = failure;
    manual = false;
    loading = true;
    try {
      info = await call('get_recovery_status');
    } catch (e) {
      error = errorOf(e);
    } finally {
      loading = false;
    }
  }
  async function resolve(path: string, choice: 'local' | 'remote' | 'edited') {
    loading = true;
    error = null;
    try {
      info = await call('resolve_conflict', { path, choice });
    } catch (e) {
      await read(errorOf(e));
    } finally {
      loading = false;
    }
  }
  async function finish(
    action: 'continue_sync' | 'finish_recovery' | 'cancel_interrupted_backup',
  ) {
    if (!info || loading) return;
    loading = true;
    error = null;
    try {
      oncomplete(
        action === 'cancel_interrupted_backup'
          ? await call(action, { operationId: info.operationId })
          : await call(action),
      );
    } catch (e) {
      await read(errorOf(e));
    } finally {
      loading = false;
    }
  }
</script>

<ErrorMessage
  error={error ??
    (info?.error?.code === 'conflicts' ? null : info?.error) ??
    null}
/>
{#if loading}<p role="status">
    {progress ?? (info ? 'Working…' : 'Checking recovery…')}
  </p>{/if}
{#if !info}
  {#if !loading}<button class="full" onclick={() => read()}>Check again</button
    >{/if}
{:else}
  <h3>Stopped while {(steps[info.phase] ?? 'Syncing').toLowerCase()}</h3>
  <p class="muted">{info.reason}</p>
  {#if info.canCancel}
    <div class="notice">
      Cancelling keeps your current files and all backup copies. Automatic sync
      will be off. Review your changes before starting a new sync.
    </div>
    <button
      class="full"
      class:primary={!info.canResume}
      disabled={loading}
      onclick={() => finish('cancel_interrupted_backup')}
      >Cancel interrupted backup</button
    >
  {:else if info.conflicts.length}
    <p class="muted">
      Automation is paused. Both versions are saved before you choose.
    </p>
  {/if}
  {#each info.conflicts as file}<div class="conflict-file">
      <h3>{file.path}</h3>
      {#if file.resolved}<p class="green">Resolved</p>{:else}
        <div class="conflict-preview">
          <h4>
            Local {#if file.local === null}· deleted{/if}
          </h4>
          <CodePreview
            path={file.path}
            text={file.local ?? 'File deleted locally'}
          />
        </div>
        <div class="conflict-preview">
          <h4>
            Remote {#if file.remote === null}· deleted{/if}
          </h4>
          <CodePreview
            path={file.path}
            text={file.remote ?? 'File deleted remotely'}
          />
        </div>
        {#if file.binary}<p class="hint">
            Binary conflict. Choosing a side preserves its complete bytes.
          </p>{/if}{#if file.truncated}<p class="hint">
            Previews are limited to 64 KiB; full versions are saved.
          </p>{/if}
        <div class="two-buttons">
          <button disabled={loading} onclick={() => resolve(file.path, 'local')}
            >Keep Local</button
          ><button
            disabled={loading}
            onclick={() => resolve(file.path, 'remote')}>Accept Remote</button
          >
        </div>
        <button
          class="full"
          disabled={loading}
          onclick={async () => {
            try {
              await call('open_conflict_editor', { path: file.path });
            } catch (e) {
              error = errorOf(e);
            }
          }}>Open in Editor</button
        ><button
          class="text-button full"
          disabled={loading}
          onclick={() => resolve(file.path, 'edited')}
          >Mark editor changes resolved</button
        >
      {/if}
    </div>{/each}
  {#if info.canResume}
    <button
      class="primary full"
      disabled={loading}
      onclick={() => finish('continue_sync')}>Continue Sync</button
    >
  {/if}
  {#if !info.canCancel}
    <details class="manual-recovery">
      <summary>Finish recovery in a Git client</summary>
      <p>
        Preserve your files, inspect the saved stash and <code
          >refs/lazysync/backups</code
        >, and finish any Git operation first. The app retains all recovery
        backups and stashes.
      </p>
      <label class="check-label"
        ><input type="checkbox" bind:checked={manual} /> I have reconciled my files
        and saved stash.</label
      ><button
        class="full"
        disabled={!manual || loading}
        onclick={() => finish('finish_recovery')}
        >Finish Recovery · turn automation off</button
      >
    </details>
  {/if}
{/if}
