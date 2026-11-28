<script lang="ts">
  import { onMount } from 'svelte';
  import { SIZES, applicable, fmtBytes, measureOnce, median, runAll, type Sample } from './lib/bench';
  import { isTauri, loadConfig, makeVariants, type Config, type Variant } from './lib/transports';

  let cfg = $state<Config | null>(null);
  let variants = $state<Variant[]>([]);
  let selected = $state<Record<string, boolean>>({});
  let size = $state(SIZES[2]);
  let status = $state('loading config…');
  let last = $state<Sample | null>(null);
  let samples = $state<Sample[]>([]);
  let running = $state(false);

  const total = (s: Sample) => s.t_ready - s.t_req;
  const callback = (s: Sample) => s.cb_end - s.cb_start;
  /** Per request, from the whole batch (see batchFor). */
  const perRequest = (s: Sample) => (s.t_ready - s.batch_start) / s.batch;
  const overhead = (s: Sample) => (s.t_ready - s.batch_start - s.callback_sum) / s.batch;

  function cell(variant: string, n: number): string {
    const xs = samples.filter((s) => s.variant === variant && s.n === n);
    if (!xs.length) return '';
    return `${median(xs.map(perRequest)).toFixed(2)} (${median(xs.map(overhead)).toFixed(2)})`;
  }

  async function runOnce(v: Variant) {
    try {
      last = await measureOnce(v, size);
      status = `${v.id}: ok`;
    } catch (e) {
      status = `${v.id}: ${e}`;
    }
  }

  async function runSelected() {
    if (!cfg) return;
    running = true;
    samples = [];
    let error: string | null = null;
    try {
      const chosen = variants.filter((v) => selected[v.id]);
      samples = await runAll(chosen, (msg, s) => {
        status = msg;
        if (s) last = s;
      });
      status = `done: ${samples.length} samples`;
    } catch (e) {
      error = String(e);
      status = `error: ${error}`;
    }
    running = false;
    await fetch(`${cfg.python_url}/results`, {
      method: 'POST',
      body: JSON.stringify({
        mode: cfg.mode,
        engine: isTauri ? 'tauri-webview' : 'browser',
        user_agent: navigator.userAgent,
        error,
        samples: $state.snapshot(samples),
      }),
    });
  }

  onMount(async () => {
    try {
      cfg = await loadConfig();
      variants = makeVariants(cfg);
      selected = Object.fromEntries(variants.map((v) => [v.id, true]));
      status = 'ready';
      if (cfg.autorun) await runSelected();
    } catch (e) {
      status = `config error: ${e}`;
    }
  });
</script>

<main>
  <h1>Web latency spike</h1>
  <p class="muted">
    mode <b>{cfg?.mode ?? '?'}</b> · {isTauri ? 'Tauri webview' : 'browser'} · {navigator.userAgent}
  </p>

  <section>
    <label>
      size
      <select bind:value={size} disabled={running}>
        {#each SIZES as n}<option value={n}>{fmtBytes(n)}</option>{/each}
      </select>
    </label>
    <button onclick={runSelected} disabled={running || !cfg}>Run all selected</button>
    <span class="status">{status}</span>
  </section>

  <table>
    <thead>
      <tr>
        <th></th><th>variant</th><th></th>
        {#each SIZES as n}<th>{fmtBytes(n)}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each variants as v (v.id)}
        <tr>
          <td><input type="checkbox" bind:checked={selected[v.id]} disabled={running} /></td>
          <td>{v.label}</td>
          <td><button onclick={() => runOnce(v)} disabled={running}>once</button></td>
          {#each SIZES as n}
            <td class="num">{applicable(v, n) ? cell(v.id, n) : '–'}</td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="muted">Cells: median click→usable typed array in ms (in parentheses: minus the Python callback itself).</p>

  {#if last}
    <section class="last">
      <b>last request</b> ({last.variant}, {fmtBytes(last.n)}, batch of {last.batch}):
      total {total(last).toFixed(2)} ms ·
      req→callback {(last.cb_start - last.t_req).toFixed(2)} ·
      callback {callback(last).toFixed(2)} ·
      callback→send {(last.send - last.cb_end).toFixed(2)} ·
      send→received {(last.t_recv - last.send).toFixed(2)} ·
      decode {(last.t_ready - last.t_recv).toFixed(2)}
    </section>
  {/if}
</main>

<style>
  main { padding: 1rem 1.5rem; }
  h1 { font-size: 1.3rem; margin: 0 0 0.25rem; }
  .muted { color: #8a8f98; font-size: 0.85rem; }
  section { margin: 0.75rem 0; display: flex; gap: 0.75rem; align-items: center; flex-wrap: wrap; }
  .status { font-family: ui-monospace, monospace; font-size: 0.85rem; }
  table { border-collapse: collapse; font-size: 0.85rem; }
  th, td { padding: 0.25rem 0.6rem; border-bottom: 1px solid #2a2e35; text-align: left; }
  td.num { font-family: ui-monospace, monospace; text-align: right; white-space: nowrap; }
  .last { font-family: ui-monospace, monospace; font-size: 0.8rem; }
</style>
