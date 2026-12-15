<script lang="ts">
  import { untrack } from "svelte";
  import { api, type ProjectSummary, type QuoteSettings } from "../../lib/api";
  import { computeBom } from "../../lib/bom";
  import { duration, grams, money, rate } from "../../lib/format";
  import { computeQuote, quoteFor, saveQuoteDefaults } from "../../lib/quote.svelte";
  import QuoteSheet from "../../lib/QuoteSheet.svelte";
  import { go, pandora, toast } from "../../lib/stores.svelte";
  import Icon from "../../lib/ui/Icon.svelte";

  let { summary, refresh }: { summary: ProjectSummary; refresh: () => Promise<void> } = $props();

  // Local copy of the project's quote settings; saved shortly after each change.
  let q = $state<QuoteSettings>(untrack(() => quoteFor(summary)));
  let printing = $state(false);

  const t = $derived(summary.totals);
  const units = $derived(Math.max(1, Math.round(q.units) || 1));
  const linked = $derived(pandora.snapshot?.projects.find((p) => p.id === summary.project.pandoraProjectId) ?? null);
  const bom = $derived(linked && pandora.snapshot ? computeBom(linked, pandora.snapshot, units) : null);
  const quote = $derived(computeQuote(summary, q, bom));

  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let loaded = false;
  $effect(() => {
    const snapshot = $state.snapshot(q);
    if (!loaded) {
      loaded = true;
      return;
    }
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => api.setProjectQuote(summary.project.id, snapshot).then(refresh), 400);
  });

  // Calibration from files that have slicer weights.
  const ratio = $derived(t.slicerFiles && t.slicerEstimateG > 0 ? t.slicerWeightG / t.slicerEstimateG : null);

  async function applyCalibration() {
    if (!ratio) return;
    const s = { ...summary.project.settings, calibrationFactor: +(summary.project.settings.calibrationFactor * ratio).toFixed(4) };
    await api.setProjectSettings(summary.project.id, summary.project.materialId, s);
    toast(`Calibration set to ×${s.calibrationFactor}`, "ok");
    refresh();
  }

  async function saveDefaults() {
    await saveQuoteDefaults($state.snapshot(q));
    toast("Saved as the default rates for new quotes", "ok");
  }

  // Effective flow measured from models that have a slicer time.
  const measuredFlow = $derived.by(() => {
    let vol = 0;
    let secs = 0;
    for (const f of summary.files)
      if (f.slicerTimeS && f.estimate) {
        vol += f.estimate.materialVolumeMm3;
        secs += f.slicerTimeS;
      }
    return secs > 0 ? +(vol / secs).toFixed(1) : null;
  });

  const share = (v: number) => (quote.total > 0 ? (v / quote.total) * 100 : 0);
  const num = (v: string, min = 0) => Math.max(min, Number(v) || 0);
</script>

<div class="page fade-in">
  <div class="grid">
    <!-- Quote result -->
    <section class="panel hero">
      <div class="top">
        <div class="total">
          <span class="label">Quote{units > 1 ? ` · ${units} units` : ""}</span>
          <span class="amount mono">{money(quote.total)}</span>
          <span class="faint">
            {#if units > 1}{money(quote.perUnit)} per unit ·{/if}
            cost {money(quote.subtotal)} + {q.marginPct}% margin {money(quote.margin)}
          </span>
        </div>
        <button class="primary" onclick={() => (printing = true)} disabled={quote.total <= 0}><Icon name="file" size={14} /> Export PDF</button>
      </div>

      {#if quote.total > 0}
        <div class="split" aria-hidden="true">
          <span style:width="{share(quote.prints * units)}%" class="c-prints"></span>
          <span style:width="{share(quote.electronics * units)}%" class="c-elec"></span>
          <span style:width="{share(quote.labour * units + q.fixedCost)}%" class="c-labour"></span>
          <span style:width="{share(quote.margin)}%" class="c-margin"></span>
        </div>
      {/if}

      <table class="lines">
        <tbody>
          {#each quote.lines as l}
            <tr>
              <td>{l.label}<span class="faint detail">{l.detail}</span></td>
              <td class="num">{money(l.amount)}</td>
            </tr>
          {/each}
          <tr class="sub"><td>Cost</td><td class="num">{money(quote.subtotal)}</td></tr>
          <tr><td>Margin <span class="faint detail">{q.marginPct}%</span></td><td class="num">{money(quote.margin)}</td></tr>
          <tr class="grand"><td>Total</td><td class="num">{money(quote.total)}</td></tr>
        </tbody>
      </table>

      <div class="facts">
        <span><Icon name="layers" size={13} /> {grams(t.weightG * units)} filament</span>
        <span title={quote.estimatedTimeFiles ? "Some times are estimated from volume ÷ average flow" : "From slicer files"}>
          ⏱ {duration(quote.timeS * units)} printing{quote.estimatedTimeFiles ? ` (${quote.estimatedTimeFiles} model${quote.estimatedTimeFiles > 1 ? "s" : ""} ≈ estimated)` : ""}
        </span>
        {#if bom && q.includeBom && bom.shortLines}<span class="warn"><Icon name="alert" size={13} /> {bom.shortLines} BOM line{bom.shortLines > 1 ? "s" : ""} short for {units}</span>{/if}
        {#if quote.unpricedFiles}<span class="warn"><Icon name="alert" size={13} /> {quote.unpricedFiles} model{quote.unpricedFiles > 1 ? "s" : ""} without a supplier rate</span>{/if}
      </div>
    </section>

    <!-- Inputs -->
    <section class="panel form">
      <div class="field">
        <span class="label">Who prints it</span>
        <div class="seg">
          <button class:on={q.basis === "supplier"} onclick={() => (q.basis = "supplier")}>Supplier (₹/g)</button>
          <button class:on={q.basis === "own"} onclick={() => (q.basis = "own")}>My printer</button>
        </div>
      </div>
      <div class="pair">
        <div class="field">
          <span class="label">Units</span>
          <div class="stepper">
            <button class="icon sm" onclick={() => (q.units = Math.max(1, units - 1))} aria-label="Fewer units">−</button>
            <input type="number" min="1" value={units} aria-label="Units" onchange={(e) => (q.units = num(e.currentTarget.value, 1))} />
            <button class="icon sm" onclick={() => (q.units = units + 1)} aria-label="More units">+</button>
          </div>
        </div>
        <label class="field">
          <span class="label">Margin %</span>
          <input type="number" min="0" step="1" value={q.marginPct} onchange={(e) => (q.marginPct = num(e.currentTarget.value))} />
        </label>
      </div>
      {#if q.basis === "own"}
        <div class="pair">
          <label class="field" title="Electricity, wear and printer time">
            <span class="label">Machine ₹/hour</span>
            <input type="number" min="0" step="1" value={q.machineRate} onchange={(e) => (q.machineRate = num(e.currentTarget.value))} />
          </label>
          <label class="field" title="Used only for models without a slicer time">
            <span class="label">Avg flow mm³/s</span>
            <input type="number" min="0.5" step="0.5" value={q.flowMm3s} onchange={(e) => (q.flowMm3s = num(e.currentTarget.value, 0.5))} />
          </label>
        </div>
        {#if measuredFlow && Math.abs(measuredFlow - q.flowMm3s) >= 0.1}
          <button class="sm ghost hint" onclick={() => (q.flowMm3s = measuredFlow)} title="Measured from models with a slicer time">
            Your slicer files average {measuredFlow} mm³/s · use it
          </button>
        {/if}
      {/if}
      <div class="pair">
        <label class="field">
          <span class="label">Labour ₹ / unit</span>
          <input type="number" min="0" step="10" value={q.labourPerUnit} onchange={(e) => (q.labourPerUnit = num(e.currentTarget.value))} />
        </label>
        <label class="field">
          <span class="label">Fixed ₹ / job</span>
          <input type="number" min="0" step="10" value={q.fixedCost} onchange={(e) => (q.fixedCost = num(e.currentTarget.value))} />
        </label>
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={q.includeBom} disabled={!bom} />
        <span class="grow">Include electronics BOM {bom ? `(${money(bom.cost / units)} / unit)` : ""}</span>
        {#if !bom}<button class="sm ghost" onclick={() => go({ view: "project", id: summary.project.id, tab: "bom" })}>Add a BOM</button>{/if}
      </label>
      <button class="sm ghost save-def" onclick={saveDefaults} title="Use these rates, margin and your details for new projects">
        <Icon name="check" size={13} /> Save rates as default
      </button>

      <hr />
      <span class="label">On the PDF</span>
      <div class="pair">
        <label class="field"><span class="label faint">Customer</span><input bind:value={q.customer} placeholder="Name / company" /></label>
        <label class="field"><span class="label faint">Quote no.</span><input bind:value={q.ref} placeholder="Q-001" /></label>
      </div>
      <label class="field"><span class="label faint">From (you)</span><textarea rows="2" bind:value={q.seller} placeholder="Your name or business, phone, email"></textarea></label>
      <label class="field"><span class="label faint">Notes</span><textarea rows="2" bind:value={q.notes} placeholder="Colours, delivery, payment terms…"></textarea></label>
      <label class="field inline">
        <span class="label faint">Valid for</span>
        <input type="number" min="1" value={q.validDays} onchange={(e) => (q.validDays = num(e.currentTarget.value, 1))} />
        <span class="faint">days</span>
      </label>
    </section>
  </div>

  <div class="panel">
    <div class="section-head"><h2>Printed parts by material</h2></div>
    <table>
      <thead>
        <tr><th>Material</th><th class="num">Models</th><th class="num">Weight</th><th class="num">Supplier rate</th><th class="num">Supplier</th><th class="num">Own spool</th></tr>
      </thead>
      <tbody>
        {#each summary.byMaterial as m}
          <tr>
            <td><div class="row"><span class="swatch" style:background={m.color || "#555"}></span>{m.name}</div></td>
            <td class="num">{m.files}</td>
            <td class="num">{grams(m.weightG * units)}</td>
            <td class="num">{m.supplierRate ? rate(m.supplierRate) : "—"}</td>
            <td class="num">{m.supplierRate ? money(m.supplierCost * units) : "—"}</td>
            <td class="num muted">{money(m.filamentCost * units)}</td>
          </tr>
        {:else}
          <tr><td colspan="6" class="faint">No analysed models yet.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="panel calib">
    <div>
      <h2>Estimate accuracy</h2>
      {#if ratio}
        <p class="muted">
          Across {t.slicerFiles} model{t.slicerFiles > 1 ? "s" : ""} with slicer weights, your slicer reports
          <b>{grams(t.slicerWeightG)}</b> and Bench estimates <b>{grams(t.slicerEstimateG)}</b>
          ({((t.slicerEstimateG / t.slicerWeightG - 1) * 100).toFixed(1)}%).
        </p>
      {:else}
        <p class="muted">Load slicer files (or type slicer weights) on the Models tab. Bench uses them for the quote and shows how far off the estimate is.</p>
      {/if}
    </div>
    {#if ratio && Math.abs(ratio - 1) > 0.005}
      <button onclick={applyCalibration}>Calibrate estimates ×{ratio.toFixed(3)}</button>
    {/if}
  </div>
</div>

{#if printing}
  <QuoteSheet {summary} {quote} bom={q.includeBom ? bom : null} ondone={() => (printing = false)} />
{/if}

<style>
  .page {
    height: 100%;
    overflow: auto;
    padding: 20px;
    display: grid;
    gap: 14px;
    align-content: start;
    max-width: 1180px;
  }
  .grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 360px;
    gap: 14px;
    align-items: start;
  }
  .hero {
    padding: 20px;
    display: grid;
    gap: 16px;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 16px;
  }
  .total {
    display: grid;
    gap: 2px;
  }
  .label {
    font-size: 12px;
    color: var(--body);
  }
  .amount {
    font-size: 40px;
    line-height: 48px;
    font-weight: 600;
    letter-spacing: -0.04em;
  }
  .split {
    display: flex;
    height: 6px;
    border-radius: 3px;
    overflow: hidden;
    gap: 2px;
    background: var(--surface-2);
  }
  .c-prints {
    background: #5aa9e6;
  }
  .c-elec {
    background: #8b7cf6;
  }
  .c-labour {
    background: #f5a524;
  }
  .c-margin {
    background: #4ade80;
  }
  .lines td {
    padding: 8px 0;
  }
  .lines .detail {
    margin-left: 8px;
    font-size: 12px;
  }
  .lines .sub td {
    color: var(--body);
    border-top: 1px solid var(--border-strong);
  }
  .lines .grand td {
    font-size: 15px;
    font-weight: 600;
    color: var(--ink);
    border-bottom: none;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    font-size: 12.5px;
    color: var(--body);
  }
  .facts span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .warn {
    color: var(--warn) !important;
  }
  .form {
    padding: 16px;
    display: grid;
    gap: 12px;
  }
  .field {
    display: grid;
    gap: 5px;
    min-width: 0;
  }
  .field.inline {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .field.inline > input {
    width: 70px;
  }
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 10px;
  }
  .field > input,
  .field > textarea {
    width: 100%;
    min-width: 0;
  }
  .seg button {
    flex: 1;
  }
  .stepper {
    display: flex;
    gap: 4px;
  }
  .stepper input {
    width: 100%;
    min-width: 0;
    text-align: center;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--body);
  }
  .hint {
    justify-self: start;
    margin-top: -4px;
    color: var(--link);
  }
  .save-def {
    justify-self: start;
  }
  hr {
    border: none;
    border-top: 1px solid var(--border);
    margin: 2px 0;
    width: 100%;
  }
  .section-head {
    padding: 14px 16px 6px;
  }
  .panel table th:first-child,
  .panel table td:first-child {
    padding-left: 16px;
  }
  .panel tbody tr:last-child td {
    border-bottom: none;
  }
  .calib {
    padding: 16px;
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .calib > div {
    flex: 1;
  }
  .calib p {
    margin: 4px 0 0;
  }
  .calib b {
    color: var(--ink);
  }
</style>
