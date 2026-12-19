<script lang="ts">
  import type { StatusSnapshot } from '../lib/models';
  import { relative, tone } from '../lib/format';
  let { status }: { status: StatusSnapshot } = $props();
  let color = $derived(tone(status));
</script>

<div class="status-block" aria-live="polite" aria-atomic="true">
  <div class="status-summary">
    <span class="status-light {color}"></span>
    <strong>{status.label}</strong>
    {#if status.phase === 'idle' && !status.recovery}
      <time
        aria-label={'Last synced ' + relative(status.lastSync)}
        title={status.lastSync ?? 'Not synced yet'}
        >{relative(status.lastSync)}</time
      >
    {/if}
  </div>
  {#if status.connectivity === 'unavailable'}
    <p>Offline · changes stay local</p>
  {:else if status.ahead || status.behind}
    <p>{status.ahead} ahead · {status.behind} behind origin</p>
  {/if}
  <div class="change-counts">
    <span><b>{status.changes.added}</b> added</span>
    <span><b>{status.changes.modified}</b> edited</span>
    <span><b>{status.changes.deleted}</b> removed</span>
  </div>
</div>
