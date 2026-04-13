<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useChat } from '../stores/chat';

const chat = useChat();

// Local draft state — edits commit on blur or Enter.
const name = ref('');
const version = ref('');
const title = ref('');
const description = ref('');
const saving = ref(false);

const hasManifest = computed(() => !!chat.manifest);

watch(
  () => chat.manifest,
  (m) => {
    if (!m) return;
    name.value = m.name ?? '';
    version.value = m.version ?? '0.1.0';
    title.value = m.title ?? '';
    description.value = m.description ?? '';
  },
  { immediate: true, deep: true },
);

async function commit(field: 'name' | 'version' | 'title' | 'description', value: string) {
  if (!chat.manifest) return;
  const current = chat.manifest as any;
  if ((current[field] ?? '') === value) return;
  saving.value = true;
  try {
    const res = await fetch('/api/meta', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ [field]: value }),
    });
    // Optimistic local update so the header/sidebar reflect the change
    // immediately — the server-side manifest is updated but it doesn't
    // push a manifest_update event.
    if (res.ok && chat.manifest) {
      (chat.manifest as any)[field] = value;
    }
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <section class="meta-editor">
    <h3>Game metadata</h3>
    <template v-if="!hasManifest">
      <div style="color: var(--muted); font-size: 13px;">
        No game yet. Tell the designer the game's name to get started.
      </div>
    </template>
    <template v-else>
      <label>Name</label>
      <input v-model="name" @blur="commit('name', name)" @keydown.enter.prevent="commit('name', name)" />
      <label>Version</label>
      <input v-model="version" @blur="commit('version', version)" @keydown.enter.prevent="commit('version', version)" />
      <label>Title</label>
      <input v-model="title" @blur="commit('title', title)" @keydown.enter.prevent="commit('title', title)" />
      <label>Description</label>
      <textarea rows="3" v-model="description" @blur="commit('description', description)"></textarea>
      <div v-if="saving" class="saving">saving…</div>
    </template>
  </section>
</template>

<style scoped>
.meta-editor { display: flex; flex-direction: column; gap: 4px; }
label { font-size: 11px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; margin-top: 4px; }
input, textarea { width: 100%; font-size: 13px; }
.saving { font-size: 11px; color: var(--muted); margin-top: 4px; }
</style>
