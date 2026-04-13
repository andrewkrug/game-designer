<script setup lang="ts">
import { ref, watch, computed } from 'vue';
import type { Level } from '../types';
import { useChat } from '../stores/chat';
import { useToasts } from '../stores/toasts';
import RefinePopover from './RefinePopover.vue';
import ExpandableTextarea from './ExpandableTextarea.vue';

const props = defineProps<{ level: Level; index: number }>();
const chat = useChat();
const toasts = useToasts();

// Local draft mirrors the level; commits go back to the backend through
// the /api/meta-style endpoint below so edits feel real-time.
const title = ref('');
const caption = ref('');
const minSeconds = ref<number>(0);
const durationSeconds = ref<number>(0);
const mode = ref<'realtime' | 'fixed'>('realtime');
const tiles = ref('');
const saving = ref(false);
const dirtyField = ref<string | null>(null);

function syncFromProp() {
  const l = props.level;
  title.value = l.title ?? '';
  caption.value = l.load_screen?.caption ?? '';
  const t = l.load_screen?.timing as any;
  if (t?.mode === 'fixed') {
    mode.value = 'fixed';
    durationSeconds.value = t.duration_seconds ?? 3;
    minSeconds.value = 0;
  } else {
    mode.value = 'realtime';
    minSeconds.value = t?.min_seconds ?? 0;
    durationSeconds.value = 0;
  }
  tiles.value = l.tiles.join('\n');
}
watch(() => props.level, syncFromProp, { immediate: true, deep: true });

const bgUrl = computed(() => {
  const key = props.level.background_image;
  if (!key || !chat.manifest) return null;
  const file = chat.manifest.assets.sprites[key] ?? key;
  return `/game-assets/${file}`;
});

async function patch(body: any, label: string) {
  saving.value = true; dirtyField.value = label;
  try {
    const res = await fetch(`/api/level/${encodeURIComponent(props.level.id)}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
    if (!res.ok) { toasts.push('err', `update ${label}: ${res.status}`); return; }
    // Optimistic local merge: the server accepted the patch; reflect the
    // change in the reactive manifest so the UI updates before the agent
    // emits a new manifest_update.
    if (chat.manifest) {
      const lvls = chat.manifest.mission?.levels ?? [];
      const idx = lvls.findIndex(l => l.id === props.level.id);
      if (idx >= 0) Object.assign(lvls[idx] as any, body);
    }
  } finally {
    saving.value = false;
    setTimeout(() => { if (dirtyField.value === label) dirtyField.value = null; }, 600);
  }
}

function onTitleBlur() {
  if (title.value !== (props.level.title ?? '')) patch({ title: title.value }, 'title');
}
function onCaptionBlur() {
  if (caption.value !== (props.level.load_screen?.caption ?? '')) {
    patch({ load_screen: { ...(props.level.load_screen ?? {}), caption: caption.value } }, 'caption');
  }
}
function onTimingChange() {
  const timing = mode.value === 'fixed'
    ? { mode: 'fixed', duration_seconds: Number(durationSeconds.value) || 3 }
    : { mode: 'realtime', min_seconds: Number(minSeconds.value) || 0 };
  patch({ load_screen: { ...(props.level.load_screen ?? {}), timing } }, 'timing');
}
function onTilesBlur() {
  const next = tiles.value.split('\n').filter(l => l.length > 0);
  if (next.length && next.join('\n') !== props.level.tiles.join('\n')) {
    patch({ tiles: next, width: Math.max(...next.map(r => r.length)), height: next.length }, 'tiles');
  }
}
</script>

<template>
  <div class="level-card">
    <div class="level-head">
      <span class="num">{{ index + 1 }}</span>
      <input class="inline-input" v-model="title" @blur="onTitleBlur" @keydown.enter="onTitleBlur" :placeholder="level.id" />
      <span class="muted">{{ level.width }}×{{ level.height }}</span>
      <RefinePopover label="this level" :subject="`level '${level.id}'`" />
    </div>

    <div v-if="bgUrl" class="level-art"><img :src="bgUrl" :alt="level.background_image ?? ''" /></div>

    <label style="font-size:10.5px;color:var(--muted);text-transform:uppercase;letter-spacing:.08em;">Load screen caption</label>
    <ExpandableTextarea
      v-model="caption"
      @commit="onCaptionBlur"
      placeholder="Optional briefing shown before the level starts…"
      :rows="2"
      label="Load Screen Caption"
    />

    <div class="load-screen-badge">
      timing:
      <select v-model="mode" @change="onTimingChange" style="background:var(--bg-2);color:var(--text);border:1px solid var(--border);border-radius:5px;padding:2px 6px;font-size:11.5px;">
        <option value="realtime">realtime</option>
        <option value="fixed">fixed</option>
      </select>
      <template v-if="mode === 'realtime'">
        <span class="pill realtime">min {{ minSeconds }}s</span>
        <input type="number" step="0.1" min="0" v-model.number="minSeconds" @blur="onTimingChange" style="width:60px;padding:2px 6px;font-size:11px;" />
      </template>
      <template v-else>
        <span class="pill fixed">fixed {{ durationSeconds }}s</span>
        <input type="number" step="0.1" min="0" v-model.number="durationSeconds" @blur="onTimingChange" style="width:60px;padding:2px 6px;font-size:11px;" />
      </template>
    </div>

    <label style="font-size:10.5px;color:var(--muted);text-transform:uppercase;letter-spacing:.08em;margin-top:6px;display:block;">Tile map</label>
    <ExpandableTextarea
      v-model="tiles"
      @commit="onTilesBlur"
      :rows="8"
      label="Tile Map"
      mono
      placeholder="Tile map rows..."
    />
    <div v-if="saving && dirtyField" class="saving">saving {{ dirtyField }}…</div>
  </div>
</template>
