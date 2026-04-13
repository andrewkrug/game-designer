<script setup lang="ts">
import { ref, nextTick } from 'vue';
import { useChat } from '../stores/chat';

const props = defineProps<{ label: string; subject: string }>();
const chat = useChat();
const open = ref(false);
const text = ref('');
const ta = ref<HTMLTextAreaElement | null>(null);

async function toggle() {
  open.value = !open.value;
  if (open.value) { await nextTick(); ta.value?.focus(); }
}
function submit() {
  const body = text.value.trim();
  if (!body) return;
  chat.sendUser(`Refine ${props.subject}: ${body}`);
  text.value = '';
  open.value = false;
}
</script>

<template>
  <span class="refine">
    <button class="chip" @click="toggle" :title="`Refine ${subject}`">✦ refine</button>
    <div v-if="open" class="pop">
      <textarea
        ref="ta"
        v-model="text"
        :placeholder="`Change ${label}…  (Enter to send)`"
        rows="3"
        @keydown.enter.prevent="submit"
        @keydown.escape="open = false"
      />
      <div class="pop-bar">
        <button @click="open = false">Cancel</button>
        <button class="primary" :disabled="!text.trim() || chat.busy" @click="submit">Send</button>
      </div>
    </div>
  </span>
</template>

<style scoped>
.refine { position: relative; display: inline-block; }
.chip {
  font-size: 10.5px; padding: 2px 6px; background: transparent;
  border: 1px solid var(--border); color: var(--muted);
}
.chip:hover { color: var(--text); border-color: var(--accent); }
.pop {
  position: absolute; right: 0; top: calc(100% + 4px); z-index: 30;
  width: 260px; padding: 8px; background: var(--panel-2);
  border: 1px solid var(--border); border-radius: 8px;
}
.pop textarea { width: 100%; font-size: 12px; }
.pop-bar { display: flex; justify-content: flex-end; gap: 6px; margin-top: 6px; }
.pop-bar button { font-size: 12px; padding: 4px 10px; }
</style>
