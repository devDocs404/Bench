<script lang="ts">
  import { go, isPandoraConnected, pandora, syncPandora } from "../../lib/stores.svelte";
  import Icon from "../../lib/ui/Icon.svelte";
</script>

<div class="empty fade-in">
  <div class="icon-wrap"><Icon name="database" size={20} /></div>
  {#if isPandoraConnected()}
    <h2>{pandora.syncing ? "Loading your inventory…" : "Inventory not synced yet"}</h2>
    {#if pandora.error}<p class="err">{pandora.error}</p>{/if}
    <button class="primary" onclick={() => syncPandora()} disabled={pandora.syncing}><Icon name="refresh" size={14} /> Sync now</button>
  {:else}
    <h2>Bring your Pandora inventory into Bench</h2>
    <p>Bench reads your parts and stock from Pandora's database, keeps a copy offline, and lets you create and edit BOMs that save back to Pandora. Builds then show print cost and electronics cost together.</p>
    <button class="primary" onclick={() => go({ view: "settings" })}><Icon name="link" size={14} /> Connect Pandora</button>
  {/if}
</div>

<style>
  .err {
    color: var(--danger);
  }
</style>
