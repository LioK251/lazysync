<script lang="ts">
  import { onMount } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import Icon from './Icon.svelte';
  import { call, errorOf, mac, hide } from '../lib/api';
  import {
    languageFor,
    languages,
    coloredRows,
    comparisonRows,
  } from '../lib/comparison';
  import type { ComparisonList, FileComparison, AppError } from '../lib/models';
  import ErrorMessage from './ErrorMessage.svelte';
  import { formatBytes, sizeTitle, exceedsLimit } from '../lib/size';
  let {
    onclose,
    syncPanel = $bindable(),
  }: { onclose: () => void; syncPanel: boolean } = $props();
  const narrow = new MediaQuery('(width < 1200px)');
  let list = $state.raw<ComparisonList | null>(null);
  let file = $state.raw<FileComparison | null>(null);
  let selected = $state(''),
    filter = $state(''),
    override = $state('');
  let loading = $state(false),
    fileLoading = $state(false),
    paging = $state(false);
  let error = $state<AppError | null>(null);
  let request = 0,
    pageRequest = 0,
    offset = $state(0);
  let timer: ReturnType<typeof setTimeout>;
  let scroll = $state<HTMLDivElement>();
  let current = $state(-1);
  let language = $derived(override || languageFor(selected));
  let rows = $derived(
    file && !file.binary
      ? comparisonRows(file.cloud ?? '', file.local ?? '')
      : [],
  );
  let hunks = $derived(
    rows.flatMap((row, i) => (row.changed && !rows[i - 1]?.changed ? [i] : [])),
  );
  let colors = $derived(
    coloredRows(file?.cloud ?? '', file?.local ?? '', language, rows),
  );
  function jump(direction: number) {
    if (!hunks.length) return;
    current =
      current < 0
        ? direction > 0
          ? 0
          : hunks.length - 1
        : (current + direction + hunks.length) % hunks.length;
    scroll
      ?.querySelectorAll('.code-row')
      [hunks[current]]?.scrollIntoView({ block: 'center' });
  }
  function keys(e: KeyboardEvent) {
    if (
      !(syncPanel && narrow.current) &&
      e.altKey &&
      (e.key === 'ArrowDown' || e.key === 'ArrowUp') &&
      !(e.target instanceof HTMLSelectElement)
    ) {
      e.preventDefault();
      jump(e.key === 'ArrowDown' ? 1 : -1);
    }
  }
  async function select(path: string) {
    const id = ++request;
    selected = path;
    override = '';
    current = -1;
    file = null;
    fileLoading = true;
    error = null;
    try {
      const result = await call('get_file_comparison', {
        path,
        cloudOid: list?.cloudOid ?? null,
      });
      if (id === request) file = result;
    } catch (e) {
      if (id === request) error = errorOf(e);
    } finally {
      if (id === request) fileLoading = false;
    }
  }
  async function page(next: number) {
    if (!list) return;
    const id = ++pageRequest;
    paging = true;
    error = null;
    try {
      const result = await call('get_comparison_page', {
        snapshot: list.snapshot,
        query: filter,
        offset: next,
      });
      if (id !== pageRequest) return;
      list = result;
      offset = next;
      if (result.files.length && !result.files.some((f) => f.path === selected))
        void select(result.files[0].path);
      if (!result.files.length) {
        ++request;
        selected = '';
        current = -1;
        file = null;
        fileLoading = false;
      }
    } catch (e) {
      if (id === pageRequest) error = errorOf(e);
    } finally {
      if (id === pageRequest) paging = false;
    }
  }
  function search(value: string) {
    filter = value;
    paging = true;
    ++pageRequest;
    clearTimeout(timer);
    timer = setTimeout(() => void page(0), 150);
  }
  async function refresh() {
    const id = ++pageRequest;
    clearTimeout(timer);
    ++request;
    paging = false;
    loading = true;
    error = null;
    file = null;
    current = -1;
    fileLoading = false;
    list = null;
    filter = '';
    offset = 0;
    try {
      const result = await call('get_comparison_files');
      if (id !== pageRequest) return;
      list = result;
      if (list.files.length)
        void select(
          list.files.some((f) => f.path === selected)
            ? selected
            : list.files[0].path,
        );
    } catch (e) {
      if (id === pageRequest) error = errorOf(e);
    } finally {
      if (id === pageRequest) loading = false;
    }
  }
  onMount(() => {
    void refresh();
    return () => {
      ++request;
      ++pageRequest;
      clearTimeout(timer);
    };
  });
</script>

<svelte:window onkeydown={keys} />
<section class="difference-checker" aria-label="Difference checker">
  <header class="comparison-header" data-tauri-drag-region>
    <button
      class="icon-button"
      aria-label="Close difference checker"
      title="Back to sync (Esc)"
      onclick={onclose}><Icon name="back" size={18} /></button
    >
    <h2 data-tauri-drag-region>Difference checker</h2>
    <span class="comparison-caption" data-tauri-drag-region>
      {#if list}Checked {new Date(list.checkedAt).toLocaleTimeString([], {
          hour: '2-digit',
          minute: '2-digit',
        })}{:else if loading}Fetching cloud branch…{/if}
    </span>
    <div class="header-actions">
      <button
        class="icon-button"
        aria-label="Refresh cloud comparison"
        title="Refresh cloud comparison"
        onclick={refresh}
        disabled={loading}
      >
        <Icon name="sync" size={18} class={loading ? 'spin' : ''} />
      </button>
      <button
        class="icon-button"
        id="panel-toggle"
        aria-label="Sync panel"
        title={syncPanel ? 'Hide sync panel' : 'Show sync panel'}
        aria-expanded={syncPanel}
        aria-controls={syncPanel ? 'sync-panel' : undefined}
        onclick={() => (syncPanel = !syncPanel)}
        ><Icon name="panel" size={17} /></button
      >
      {#if !mac && (!syncPanel || narrow.current)}<button
          class="icon-button"
          aria-label="Hide lazysync"
          onclick={() => hide()}><Icon name="close" size={18} /></button
        >{/if}
    </div>
  </header>
  <ErrorMessage {error} />
  {#if error}<button
      class="text-button retry-comparison"
      onclick={refresh}
      disabled={loading}>Retry comparison</button
    >{/if}
  {#if loading}<div class="empty comparison-empty" role="status">
      Fetching the latest cloud files…
    </div>
  {:else if list && !list.files.length && !filter && !paging}<div
      class="empty comparison-empty"
    >
      <Icon name="cloud" size={26} />
      <h3>No differences</h3>
      <p>
        Your local files match {list.cloudOid
          ? `origin/${list.branch}`
          : 'the empty cloud branch'}.
      </p>
    </div>
  {:else if list}<div
      class="comparison-workspace"
      inert={syncPanel && narrow.current}
    >
      <aside class="comparison-files">
        <label class="sr-only" for="comparison-filter"
          >Search different files</label
        ><input
          id="comparison-filter"
          placeholder="Find a file…"
          value={filter}
          oninput={(e) => search(e.currentTarget.value)}
        />
        <p class="file-count" role="status">
          {paging
            ? 'Searching…'
            : list.total
              ? `${offset + 1}–${offset + list.files.length} of ${list.total} files`
              : 'No matching files'}
        </p>
        {#key list}
          <div class="file-list">
            {#each list.files as item}<button
                class="comparison-file"
                class:selected={selected === item.path}
                onclick={() => select(item.path)}
                aria-pressed={selected === item.path}
                title={item.path +
                  ' · Local ' +
                  formatBytes(item.localSize) +
                  ' · Cloud ' +
                  formatBytes(item.cloudSize)}
              >
                <b
                  class="file-kind {item.status}"
                  aria-label={item.status === 'localOnly'
                    ? 'Added'
                    : item.status === 'cloudOnly'
                      ? 'Removed'
                      : 'Modified'}
                  >{item.status === 'localOnly'
                    ? '+'
                    : item.status === 'cloudOnly'
                      ? '−'
                      : 'M'}</b
                ><span
                  ><strong>{item.path.split('/').pop()}</strong><small
                    >{item.path.includes('/')
                      ? item.path.slice(0, item.path.lastIndexOf('/'))
                      : item.status === 'localOnly'
                        ? 'Only local'
                        : item.status === 'cloudOnly'
                          ? 'Only cloud'
                          : 'Modified'}</small
                  >{#if exceedsLimit(item.localSize)}<small class="size-limit"
                      >Over 100 MiB · ignore before sync</small
                    >{/if}</span
                >
              </button>{/each}
          </div>
        {/key}
        {#if list.total > 100}
          <div class="pagination">
            <button
              aria-label="Previous files"
              disabled={paging || !offset}
              onclick={() => page(offset - 100)}>Previous</button
            >
            <button
              aria-label="Next files"
              disabled={paging || offset + 100 >= list.total}
              onclick={() => page(offset + 100)}>Next</button
            >
          </div>
        {/if}
      </aside>
      <div class="comparison-content">
        {#if !selected}<div class="empty comparison-empty">
            Try another filename or folder.
          </div>{:else}
          <div class="file-toolbar">
            <span title={selected}>{selected}</span>
            {#if file && !file.binary}
              <select aria-label="Syntax language" bind:value={override}>
                <option value="">Auto · {languageFor(selected)}</option>
                <option value="text">Plain text</option>
                {#each languages as lang}<option value={lang.id}
                    >{lang.name}</option
                  >{/each}
              </select>
            {/if}
          </div>
          <div class="comparison-sides">
            <span
              ><Icon name="device" size={14} />Local
              {#if file}<b class="file-size" title={sizeTitle(file.localSize)}
                  >{file.localSize === null
                    ? 'Missing'
                    : formatBytes(file.localSize)}</b
                >{/if}
            </span><span
              ><Icon name="cloud" size={14} />Cloud
              {#if file}<b class="file-size" title={sizeTitle(file.cloudSize)}
                  >{file.cloudSize === null
                    ? 'Missing'
                    : formatBytes(file.cloudSize)}</b
                >{/if}
              <small title={list.branch}
                >{list.cloudOid
                  ? `origin/${list.branch} · ${list.cloudOid.slice(0, 7)}`
                  : 'Empty branch'}</small
              ></span
            >
          </div>
          {#if fileLoading}<div class="empty" role="status">Loading file…</div>
          {:else if file?.binary}<div class="empty comparison-empty">
              <h3>Binary file</h3>
              <p>
                Text preview is unavailable. {file.local === null
                  ? 'This file exists only in the cloud.'
                  : file.cloud === null
                    ? 'This file exists only locally.'
                    : 'The local and cloud versions differ.'}
              </p>
            </div>
          {:else if file}
            {#if file.local === null || file.cloud === null}<p
                class="comparison-note"
              >
                {file.local === null
                  ? 'Missing locally. The cloud file is shown on the right.'
                  : 'Not in the cloud. The local file is shown on the left.'}
              </p>{/if}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable code needs keyboard access.) -->
            <div
              bind:this={scroll}
              class="code-scroll"
              role="region"
              aria-label="Local and cloud file comparison"
              tabindex="0"
            >
              {#await colors}<p class="empty" role="status">
                  Highlighting…
                </p>{:then lines}
                <div class="code-grid">
                  {#each rows as row, i}
                    <div
                      class="code-row"
                      class:changed={row.changed}
                      class:current={hunks[current] === i}
                    >
                      {#each ['local', 'cloud'] as side}
                        {@const number =
                          side === 'local' ? row.local : row.cloud}
                        {@const tokens =
                          side === 'local' ? lines[i].local : lines[i].cloud}
                        <div
                          class="code-cell {side}"
                          class:gap={number === null}
                        >
                          <span class="line-number"
                            >{number === null ? '' : number + 1}</span
                          >
                          <span class="change-sign" aria-hidden="true"
                            >{row.changed && number !== null
                              ? side === 'local'
                                ? '+'
                                : '−'
                              : ''}</span
                          >
                          <code
                            >{#each tokens as token}<span
                                class:word-change={token.marked}
                                style:color={token.color}>{token.content}</span
                              >{/each}</code
                          >
                        </div>
                      {/each}
                    </div>
                  {/each}
                </div>
              {/await}
              {#if !rows.length}<p class="empty">Empty file</p>{/if}
            </div>
            {#if file.truncated}<p class="comparison-note">
                Preview limited to 64 KiB per version. Changes shown apply to
                this preview.
              </p>{/if}
          {/if}
        {/if}
      </div>
    </div>{/if}
  <div class="comparison-footer" inert={syncPanel && narrow.current}>
    <span
      ><b class="localOnly">+ Added</b><b class="cloudOnly">− Removed</b></span
    >
    <div class="change-nav">
      <button
        aria-label="Previous change"
        title="Previous change (Alt + ↑)"
        disabled={!hunks.length}
        onclick={() => jump(-1)}>↑</button
      >
      <span aria-live="polite"
        >{current >= 0
          ? `${current + 1} / ${hunks.length}`
          : `${hunks.length} change${hunks.length === 1 ? '' : 's'}`}</span
      >
      <button
        aria-label="Next change"
        title="Next change (Alt + ↓)"
        disabled={!hunks.length}
        onclick={() => jump(1)}>↓</button
      >
    </div>
    <span>Read-only</span>
  </div>
</section>
