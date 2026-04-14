<script setup lang="ts">
import { ref, onMounted } from 'vue';
import { useChat } from '../stores/chat';
import { useToasts } from '../stores/toasts';

interface GameCard {
  slug: string;
  title: string;
  version: string;
  updated_at: string;
  thumbnail: string | null;
  has_box_art: boolean;
  sprite_count: number;
  audio_count: number;
  level_count: number;
}

const generating = ref<Record<string, boolean>>({});

const emit = defineEmits<{ (e: 'opened'): void }>();
const chat = useChat();
const toasts = useToasts();
const games = ref<GameCard[]>([]);
const loading = ref(true);
const newSlug = ref('');

async function refresh() {
  loading.value = true;
  try {
    const res = await fetch('/api/library');
    if (res.ok) {
      const data = await res.json();
      games.value = data.games ?? [];
    }
  } finally {
    loading.value = false;
  }
}

async function open(slug: string) {
  const res = await fetch('/api/library/open', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ slug }),
  });
  if (!res.ok) { toasts.push('err', `open '${slug}': ${res.status}`); return; }
  const body = await res.json();
  chat.manifest = body.manifest;
  // If the library dir had a runtime.wasm (we copied it on open), Preview
  // is immediately available without clicking Build first.
  try {
    const headed = await fetch('/preview/runtime.wasm', { method: 'HEAD' });
    chat.setBuilt(headed.ok);
  } catch { /* ignore */ }
  if (body.history_restored) toasts.push('info', 'conversation history restored');
  toasts.push('ok', `opened ${slug}`);
  emit('opened');
}

async function createNew() {
  const slug = newSlug.value.trim();
  if (!slug) return;
  const res = await fetch('/api/library/new', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ slug }),
  });
  if (!res.ok) {
    const msg = await res.text();
    toasts.push('err', `new '${slug}': ${msg}`);
    return;
  }
  newSlug.value = '';
  toasts.push('ok', `created ${slug}`);
  await refresh();
  // Auto-open so the chat UI mounts.
  emit('opened');
}

async function generateBoxArt(slug: string, ev: Event) {
  ev.stopPropagation();
  if (generating.value[slug]) return;
  generating.value[slug] = true;
  toasts.push('info', `generating box art for ${slug}…`);
  try {
    const res = await fetch('/api/library/box-art', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ slug }),
    });
    if (!res.ok) { toasts.push('err', `box art: ${await res.text()}`); return; }
    toasts.push('ok', `box art ready for ${slug}`);
    await refresh();
  } finally {
    generating.value[slug] = false;
  }
}

async function remove(slug: string, ev: Event) {
  ev.stopPropagation();
  if (!confirm(`Move ${slug} to trash? (Reversible — lands in library/_trash/)`)) return;
  const res = await fetch('/api/library/delete', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ slug }),
  });
  if (res.ok) { toasts.push('ok', `trashed ${slug}`); await refresh(); }
  else { toasts.push('err', `delete failed: ${res.status}`); }
}

function exportGame(slug: string, ev: Event) {
  ev.stopPropagation();
  window.open(`/api/library/export/${encodeURIComponent(slug)}`, '_blank');
}

const fileInput = ref<HTMLInputElement | null>(null);

async function importGame() {
  const input = fileInput.value;
  if (!input?.files?.length) return;
  const file = input.files[0];
  const form = new FormData();
  form.append('file', file);
  toasts.push('info', `importing ${file.name}…`);
  try {
    const res = await fetch('/api/library/import', { method: 'POST', body: form });
    if (res.ok) {
      const body = await res.json();
      toasts.push('ok', `imported ${body.slug}`);
      await refresh();
    } else {
      toasts.push('err', `import failed: ${await res.text()}`);
    }
  } catch (e: any) {
    toasts.push('err', `import error: ${e.message}`);
  }
  input.value = '';
}

function formatDate(iso: string): string {
  try { return new Date(iso).toLocaleString(); } catch { return iso; }
}

onMounted(refresh);
</script>

<template>
  <div class="library">
    <div class="library-header">
      <div>
        <h1>Game Library</h1>
        <p>Open a saved game, or start fresh.</p>
      </div>
      <div class="new-game">
        <input v-model="newSlug" placeholder="new-game-slug" @keydown.enter="createNew" />
        <button class="primary" :disabled="!newSlug.trim()" @click="createNew">+ New Game</button>
        <button @click="fileInput?.click()">Import .tar.gz</button>
        <input ref="fileInput" type="file" accept=".tar.gz,.tgz" style="display:none" @change="importGame" />
        <button @click="emit('opened')">Skip →</button>
      </div>
    </div>

    <div v-if="loading" class="placeholder">Loading library…</div>
    <div v-else-if="!games.length" class="placeholder">
      No games yet. Create one above or say Skip to start a one-off session.
    </div>
    <div v-else class="grid">
      <div v-for="g in games" :key="g.slug" class="card" @click="open(g.slug)">
        <div class="thumb">
          <img
            v-if="g.has_box_art"
            :src="`/api/library/box-art/${g.slug}?t=${g.updated_at}`"
            :alt="`${g.title} box art`"
          />
          <img v-else-if="g.thumbnail" :src="`/game-assets/${g.thumbnail}`" :alt="g.title" />
          <div v-else class="thumb-empty">{{ g.title[0]?.toUpperCase() ?? '?' }}</div>
          <button
            v-if="!g.has_box_art"
            class="box-art-btn"
            :disabled="generating[g.slug]"
            @click="generateBoxArt(g.slug, $event)"
            :title="generating[g.slug] ? 'Generating…' : 'Generate box art'"
          >{{ generating[g.slug] ? '…' : '✨ box art' }}</button>
        </div>
        <div class="meta">
          <div class="title">{{ g.title || g.slug }}</div>
          <div class="slug">{{ g.slug }}<span class="version">v{{ g.version }}</span></div>
          <div class="stats">
            {{ g.level_count }} level<span v-if="g.level_count !== 1">s</span>
            · {{ g.sprite_count }} sprites
            · {{ g.audio_count }} audio
          </div>
          <div class="updated">updated {{ formatDate(g.updated_at) }}</div>
        </div>
        <button class="export-btn" @click="exportGame(g.slug, $event)" title="Export as .tar.gz">↓</button>
        <button class="trash" @click="remove(g.slug, $event)" title="Move to trash">🗑</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.library { max-width: 1100px; margin: 0 auto; padding: 40px 32px; }
.library-header {
  display: flex; align-items: end; gap: 16px; justify-content: space-between;
  margin-bottom: 32px; flex-wrap: wrap;
}
.library-header h1 { margin: 0; font-size: 32px; letter-spacing: -0.02em; }
.library-header p { margin: 6px 0 0 0; color: var(--muted); }
.new-game { display: flex; gap: 8px; align-items: stretch; }
.new-game input { width: 220px; }
.placeholder { padding: 60px; text-align: center; color: var(--muted); border: 1px dashed var(--border); border-radius: 12px; }

.grid {
  display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 16px;
}
.card {
  position: relative; background: var(--panel); border: 1px solid var(--border);
  border-radius: 12px; overflow: hidden; cursor: pointer;
  transition: transform 120ms ease, border-color 120ms ease, box-shadow 120ms ease;
  box-shadow: var(--shadow);
}
.card:hover { border-color: var(--accent); transform: translateY(-2px); box-shadow: 0 6px 18px rgba(122,162,255,0.2); }
.thumb { aspect-ratio: 16/9; background: #000; display: flex; align-items: center; justify-content: center; }
.thumb { position: relative; }
.thumb img { width: 100%; height: 100%; object-fit: cover; image-rendering: pixelated; }
.box-art-btn {
  position: absolute; bottom: 8px; left: 8px;
  background: rgba(0,0,0,0.65); border-color: rgba(255,255,255,0.15);
  color: var(--warn); font-size: 11px; padding: 3px 10px; opacity: 0;
  transition: opacity 120ms ease;
}
.card:hover .box-art-btn { opacity: 1; }
.thumb-empty { font-size: 48px; font-weight: 700; color: var(--muted); background: linear-gradient(135deg, #1b2236, #0f1218); width: 100%; height: 100%; display: flex; align-items: center; justify-content: center; }
.meta { padding: 12px 14px; }
.meta .title { font-weight: 600; font-size: 15px; letter-spacing: -0.01em; }
.meta .slug { color: var(--muted); font-size: 11.5px; font-family: ui-monospace, monospace; margin-top: 2px; display: flex; gap: 6px; align-items: center; }
.meta .slug .version { background: var(--panel-2); padding: 1px 7px; border-radius: 10px; border: 1px solid var(--border); }
.meta .stats { color: var(--muted); font-size: 12px; margin-top: 6px; }
.meta .updated { color: var(--muted); font-size: 11px; margin-top: 2px; opacity: 0.7; }
.export-btn {
  position: absolute; top: 8px; right: 42px; padding: 4px 8px;
  background: rgba(0,0,0,0.55); border-color: transparent; opacity: 0;
  transition: opacity 120ms ease; font-size: 14px;
}
.card:hover .export-btn { opacity: 1; }
.export-btn:hover { background: rgba(122,162,255,0.25); }
.trash {
  position: absolute; top: 8px; right: 8px; padding: 4px 8px;
  background: rgba(0,0,0,0.55); border-color: transparent; opacity: 0;
  transition: opacity 120ms ease;
}
.card:hover .trash { opacity: 1; }
.trash:hover { background: rgba(255,107,107,0.25); }
</style>
