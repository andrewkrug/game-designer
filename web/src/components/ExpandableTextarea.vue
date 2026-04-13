<script setup lang="ts">
import { ref, watch, nextTick } from 'vue';

const props = defineProps<{
  modelValue: string;
  placeholder?: string;
  rows?: number;
  label?: string;
  mono?: boolean;
}>();
const emit = defineEmits<{
  (e: 'update:modelValue', v: string): void;
  (e: 'commit'): void;
}>();

const fullscreen = ref(false);
const draft = ref('');
const fsTextarea = ref<HTMLTextAreaElement | null>(null);

watch(() => props.modelValue, (v) => { draft.value = v; }, { immediate: true });

async function openFullscreen() {
  draft.value = props.modelValue;
  fullscreen.value = true;
  await nextTick();
  fsTextarea.value?.focus();
}

function closeFullscreen(save: boolean) {
  if (save) {
    emit('update:modelValue', draft.value);
    nextTick(() => emit('commit'));
  }
  fullscreen.value = false;
}

function onInlineInput(e: Event) {
  emit('update:modelValue', (e.target as HTMLTextAreaElement).value);
}
</script>

<template>
  <div class="expandable-wrap">
    <textarea
      class="expandable-inline"
      :class="{ mono }"
      :rows="rows ?? 4"
      :value="modelValue"
      :placeholder="placeholder"
      @input="onInlineInput"
      @blur="$emit('commit')"
    />
    <button class="expand-btn" @click.stop="openFullscreen" title="Edit fullscreen">
      <svg width="12" height="12" viewBox="0 0 16 16" fill="none"><path d="M2 10v4h4M14 6V2h-4M2 10l4-4M14 6l-4 4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
    </button>
    <Teleport to="body">
      <div v-if="fullscreen" class="fs-overlay" @keydown.escape="closeFullscreen(false)">
        <div class="fs-chrome">
          <div class="fs-header">
            <span class="fs-label">{{ label || 'Edit' }}</span>
            <span class="fs-spacer"></span>
            <button @click="closeFullscreen(false)">Cancel</button>
            <button class="primary" @click="closeFullscreen(true)">Save</button>
          </div>
          <textarea
            ref="fsTextarea"
            class="fs-textarea"
            :class="{ mono }"
            v-model="draft"
            :placeholder="placeholder"
            @keydown.escape="closeFullscreen(false)"
            @keydown.meta.enter="closeFullscreen(true)"
            @keydown.ctrl.enter="closeFullscreen(true)"
          />
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.expandable-wrap { position: relative; }
.expandable-inline { width: 100%; resize: vertical; min-height: 60px; }
.expandable-inline.mono { font-family: ui-monospace, 'SF Mono', Menlo, monospace; font-size: 12px; }
.expand-btn {
  position: absolute; top: 4px; right: 4px;
  width: 22px; height: 22px; padding: 0;
  display: flex; align-items: center; justify-content: center;
  background: var(--panel-2); border: 1px solid var(--border);
  border-radius: 4px; color: var(--muted); cursor: pointer;
  opacity: 0; transition: opacity 120ms ease;
}
.expandable-wrap:hover .expand-btn { opacity: 1; }
.expand-btn:hover { color: var(--accent); border-color: var(--accent); }

.fs-overlay {
  position: fixed; inset: 0; z-index: 1000;
  background: rgba(0,0,0,0.75); backdrop-filter: blur(6px);
  display: flex; align-items: center; justify-content: center;
  padding: 24px;
}
.fs-chrome {
  width: 100%; max-width: 900px; height: 80vh;
  display: flex; flex-direction: column;
  background: var(--panel); border: 1px solid var(--border);
  border-radius: 14px; box-shadow: 0 20px 60px rgba(0,0,0,0.6);
  overflow: hidden;
}
.fs-header {
  display: flex; align-items: center; gap: 10px;
  padding: 12px 16px; border-bottom: 1px solid var(--border);
  background: var(--panel-2);
}
.fs-label { font-weight: 600; font-size: 14px; }
.fs-spacer { flex: 1; }
.fs-header button { font-size: 13px; padding: 6px 14px; }
.fs-textarea {
  flex: 1; width: 100%; border: none; border-radius: 0;
  background: var(--bg); color: var(--text);
  padding: 20px 24px; font-size: 14px; line-height: 1.7;
  resize: none; outline: none;
}
.fs-textarea.mono { font-family: ui-monospace, 'SF Mono', Menlo, monospace; font-size: 13px; line-height: 1.5; }
.fs-textarea:focus { box-shadow: none; }
</style>
