<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Icon from './components/Icon.svelte';
  import { call, errorOf, onStatus, hide, preview, mac } from './lib/api';
  import { acceptSnapshot } from './lib/format';
  import type { Settings, StatusSnapshot, AppError } from './lib/models';
  import Modal from './components/Modal.svelte';
  import RepositoryPicker from './components/RepositoryPicker.svelte';
  import CreateRepositoryModal from './components/CreateRepositoryModal.svelte';
  import SettingsPanel from './components/SettingsPanel.svelte';
  import HistoryPanel from './components/HistoryPanel.svelte';
  import DiffViewer from './components/DiffViewer.svelte';
  import ConflictResolver from './components/ConflictResolver.svelte';
  import StatusIndicator from './components/StatusIndicator.svelte';
  import ErrorMessage from './components/ErrorMessage.svelte';
  import DifferenceChecker from './components/DifferenceChecker.svelte';
  import ResizeGrip from './components/ResizeGrip.svelte';
  let settings = $state<Settings | null>(null);
  let status = $state<StatusSnapshot | null>(null);
  let panel = $state<
    | 'repositories'
    | 'create'
    | 'settings'
    | 'history'
    | 'diff'
    | 'recovery'
    | null
  >(null);
  let busy = $state(false);
  let comparisonOpen = $state(false);
  let syncPanel = $state(false);
  let checkerButton = $state<HTMLButtonElement>();
  let error = $state<AppError | null>(null);
  let active = $derived(
    settings?.repositories.find((r) => r.remote.id === settings?.activeId),
  );
  let title = $derived(
    (
      {
        repositories: 'Repositories',
        create: 'Create private repository',
        settings: 'Settings',
        history: 'Commit history',
        diff: 'Pending changes',
        recovery: 'Recover sync',
      } as const
    )[panel ?? 'settings'],
  );
  let operating = $derived(
    busy || (!!status && !['idle', 'paused'].includes(status.phase)),
  );
  async function refresh() {
    settings = await call('get_settings');
    status = await call('get_status');
  }
  async function changed(next: Settings) {
    settings = next;
    status = await call('get_status');
    panel = null;
    error = null;
  }
  async function sync() {
    busy = true;
    error = null;
    try {
      status = await call('sync_now');
      await refresh();
    } catch (e) {
      error = errorOf(e);
      if (error.code !== 'busy') {
        try {
          await refresh();
        } catch {}
      }
    } finally {
      busy = false;
    }
  }
  async function compare(open: boolean) {
    try {
      await call('set_comparison_open', { open });
      comparisonOpen = open;
      syncPanel = false;
      await tick();
      if (!open) checkerButton?.focus();
    } catch (e) {
      error = errorOf(e);
      if (comparisonOpen) syncPanel = true;
    }
  }
  onMount(() => {
    let disposed = false;
    let unsubscribe = () => {};
    void (async () => {
      try {
        unsubscribe = await onStatus((next) => {
          if (settings && acceptSnapshot(status, next, settings.activeId))
            status = next;
        });
        if (disposed) {
          unsubscribe();
          return;
        }
        await refresh();
      } catch (e) {
        error = errorOf(e);
      }
    })();
    return () => {
      disposed = true;
      unsubscribe();
    };
  });
  function collapsePanel() {
    syncPanel = false;
    document.getElementById('panel-toggle')?.focus();
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape' && !panel) {
      if (syncPanel) collapsePanel();
      else if (comparisonOpen) void compare(false);
      else void hide();
    }
  }
</script>

<svelte:window onkeydown={key} />
<div class="app-shell" class:expanded={comparisonOpen}>
  {#if comparisonOpen}<DifferenceChecker
      bind:syncPanel
      onclose={() => compare(false)}
    />{/if}
  {#if !comparisonOpen || syncPanel}
    <main class="flyout" id="sync-panel">
      <header class="app-header" data-tauri-drag-region>
        {#if comparisonOpen}
          <h1 data-tauri-drag-region>Sync overview</h1>
          <button
            class="icon-button"
            aria-label="Collapse sync panel"
            onclick={collapsePanel}><Icon name="close" /></button
          >
        {:else}
          <div class="wordmark" data-tauri-drag-region>
            <Icon name="sync" size={16} />
            <h1 data-tauri-drag-region>lazysync</h1>
            {#if preview}<span class="badge">Preview</span>{/if}
          </div>
          <div class="header-actions">
            <button
              class="icon-button"
              onclick={() => (panel = 'settings')}
              aria-label="Settings"
              disabled={operating}><Icon name="settings" size={17} /></button
            >{#if !mac}<button
                class="icon-button"
                onclick={() => hide()}
                aria-label="Hide lazysync"
                ><Icon name="close" size={17} /></button
              >{/if}
          </div>
        {/if}
      </header>
      <div class="content">
        <button
          class="repository-selector"
          aria-label={active
            ? 'Repository ' + active.remote.fullName
            : 'Choose a repository'}
          title={active?.remote.fullName}
          onclick={() => (panel = 'repositories')}
          disabled={operating || status?.recovery || comparisonOpen}
        >
          {#if active}
            <span class="repository-owner">{active.remote.owner}</span><span
              class="slash">/</span
            >
            <strong>{active.remote.fullName.split('/').pop()}</strong>
            {#if active.remote.private}<span
                aria-label="Private"
                title="Private"><Icon name="lock" size={14} /></span
              >{/if}
          {:else}<strong>Choose a repository</strong>{/if}
          {#if !comparisonOpen}<Icon name="down" size={18} />{/if}
        </button>
        {#if active && settings}
          <div class="meta">
            <span title={active.branch}
              ><Icon name="branch" size={14} /><span>{active.branch}</span
              ></span
            >
            <span title={settings.deviceName}
              ><Icon name="device" size={14} /><span>{settings.deviceName}</span
              ></span
            >
          </div>
        {/if}
        {#if status && active}
          <StatusIndicator {status} />
          <ErrorMessage error={error ?? status.error ?? null} />
          {#if !comparisonOpen}
            <div class="navigation-rows">
              <button
                bind:this={checkerButton}
                onclick={() => compare(true)}
                disabled={operating || status.recovery}
                aria-expanded={comparisonOpen}
                ><Icon name="difference" size={17} /><span
                  >Difference checker</span
                ><Icon name="right" size={15} /></button
              >
              <button onclick={() => (panel = 'history')} disabled={operating}
                ><Icon name="history" size={17} /><span>History</span><Icon
                  name="right"
                  size={15}
                /></button
              >
            </div>
          {/if}
          <div class="automation-row">
            <span
              >Automatic sync<small
                >{status.recovery
                  ? 'Paused for recovery'
                  : settings?.automation === 'folderIdle'
                    ? 'On folder idle'
                    : settings?.automation === 'afterChanges'
                      ? 'After file changes'
                      : 'Off'}</small
              ></span
            ><button
              class="toggle"
              role="switch"
              aria-checked={settings?.automation !== 'off'}
              aria-label="Automatic sync"
              disabled={operating || status.recovery || !settings}
              onclick={async () => {
                if (!settings) return;
                busy = true;
                try {
                  settings = await call('save_settings', {
                    deviceName: settings.deviceName,
                    commitName: settings.commitName,
                    commitEmail: settings.commitEmail,
                    automation:
                      settings.automation === 'off' ? 'afterChanges' : 'off',
                  });
                } catch (e) {
                  error = errorOf(e);
                } finally {
                  busy = false;
                }
              }}><span></span></button
            >
          </div>
        {:else if settings}<div class="empty welcome">
            <div class="intro-icon"><Icon name="branch" size={26} /></div>
            <h2>Keep your files in sync.</h2>
            <p>Choose a repository to get started.</p>
            <button class="text-button" onclick={() => (panel = 'create')}
              >Create a private repository <Icon
                name="external"
                size={14}
              /></button
            >
          </div>{:else if !error}<p role="status">Loading lazysync…</p>{/if}
        {#if !status || !active}<ErrorMessage
            error={error ?? status?.error ?? null}
          />{/if}
      </div>
      <div class="bottom-actions">
        {#if comparisonOpen}<button
            class="sync-button"
            onclick={() => compare(false)}
            ><Icon name="back" size={16} />Back to sync</button
          >
        {:else if status?.recovery}<button
            class="primary sync-button"
            onclick={() => (panel = 'recovery')}
            disabled={operating}
            ><Icon name="sync" size={19} />Review recovery</button
          >{:else if active}<button
            class="primary sync-button"
            onclick={sync}
            disabled={operating}
            ><Icon
              name="sync"
              size={19}
              class={operating ? 'spin' : ''}
            />{operating ? 'Syncing…' : 'Sync Now'}</button
          >{:else}<button
            class="primary sync-button"
            onclick={() => (panel = 'settings')}
            ><Icon name="external" size={18} />Connect GitHub</button
          >{/if}
      </div>
    </main>
  {/if}
  <ResizeGrip />
</div>
{#if panel}<Modal
    {title}
    onclose={() => {
      panel = null;
      void refresh().catch((e) => {
        error = errorOf(e);
      });
    }}
  >
    {#if panel === 'repositories' && settings}<RepositoryPicker
        {settings}
        onchange={changed}
        oncreate={() => (panel = 'create')}
      />
    {:else if panel === 'create' && settings}<CreateRepositoryModal
        {settings}
        onchange={changed}
      />
    {:else if panel === 'settings'}{#if settings}<SettingsPanel
          {settings}
          recovery={status?.recovery ?? false}
          onchange={changed}
        />{:else}<p class="muted">
          Run the native desktop app to configure lazysync.
        </p>{/if}
    {:else if panel === 'history'}<HistoryPanel
      />{:else if panel === 'diff'}<DiffViewer
      />{:else if panel === 'recovery'}<ConflictResolver
        progress={operating ? status?.label : undefined}
        oncomplete={async (next) => {
          status = next;
          panel = null;
          error = null;
          try {
            settings = await call('get_settings');
          } catch (e) {
            error = errorOf(e);
          }
        }}
      />{/if}
  </Modal>{/if}
