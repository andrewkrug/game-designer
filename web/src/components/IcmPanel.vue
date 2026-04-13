<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount } from 'vue';
import { useToasts } from '../stores/toasts';

interface IcmEntry { file: string; prompt: string; prompt_hash: string; created: string; regenerated: number }
interface IcmState { game: string; entries: Record<string, IcmEntry> }

const toasts = useToasts();
const state = ref<IcmState>({ game: '_unnamed', entries: {} });
let timer: ReturnType<typeof setInterval> | null = null;

async function refresh() {
  try {
    const res = await fetch('/api/icm');
    if (res.ok) state.value = await res.json();
  } catch {}
}
async function forget(key: string) {
  const res = await fetch('/api/icm/forget', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ key }),
  });
  if (res.ok) {
    toasts.push('ok', `forgot ${key}`);
    await refresh();
  }
}

onMounted(() => {
  refresh();
  // Poll every 4s so new ICM entries show up as assets generate.
  timer = setInterval(refresh, 4000);
});
onBeforeUnmount(() => { if (timer) clearInterval(timer); });
</script>

<template>
  <section>
    <h3>Memory (ICM) · {{ state.game }}</h3>
    <div v-if="!Object.keys(state.entries).length" style="color: var(--muted); font-size: 12.5px;">
      No memorized assets yet. Generated sprites, music, and SFX will be cached here so they don't regenerate.
    </div>
    <div v-else>
      <div v-for="(e, k) in state.entries" :key="k" class="icm-row">
        <div class="icm-row-top">
          <code class="icm-key">{{ k }}</code>
          <span class="grow"></span>
          <button class="ghost icm-forget" @click="forget(k)" title="Forget this entry so next generate regenerates">🗑</button>
        </div>
        <div class="icm-file">{{ e.file }}</div>
        <div v-if="e.regenerated > 0" class="icm-meta">regenerated {{ e.regenerated }}×</div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.icm-row { padding: 6px 8px; border-radius: 7px; font-size: 12px; transition: background 120ms; }
.icm-row:hover { background: var(--panel-2); }
.icm-row-top { display: flex; align-items: center; gap: 6px; }
.icm-key { color: var(--accent); font-family: ui-monospace, 'SF Mono', Menlo, monospace; font-size: 11.5px; background: transparent; padding: 0; }
.icm-file { color: var(--muted); font-size: 11px; margin-top: 2px; font-family: ui-monospace, monospace; }
.icm-meta { color: var(--warn); font-size: 10.5px; margin-top: 2px; }
.icm-forget { font-size: 14px; padding: 2px 6px; }
.grow { flex: 1; }
</style>
