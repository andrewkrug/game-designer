<script setup lang="ts">
import { ref, nextTick, watch } from 'vue';
import { useChat } from '../stores/chat';
import MessageItem from './MessageItem.vue';

const chat = useChat();
const input = ref('');
const listEl = ref<HTMLElement | null>(null);

function submit() {
  const text = input.value.trim();
  if (!text) return;
  chat.sendUser(text);
  input.value = '';
}

function onKey(e: KeyboardEvent) {
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault();
    submit();
  }
}

watch(
  () => chat.messages.length + chat.messages.reduce((n, m) => n + (m.kind === 'assistant' ? m.blocks.length : 0), 0),
  async () => { await nextTick(); if (listEl.value) listEl.value.scrollTop = listEl.value.scrollHeight; }
);
</script>

<template>
  <div class="chat">
    <div class="messages" ref="listEl">
      <div v-if="!chat.messages.length" class="message">
        <div class="who">game designer</div>
        <div class="bubble">
          Describe the game you want to build. I can iterate with you — generate a sprite, ask a question, revise based on your feedback. When it feels ready, hit <b>Build dist/</b> up top.
        </div>
      </div>
      <MessageItem v-for="(m, i) in chat.messages" :key="i" :msg="m" />
    </div>
    <div class="composer">
      <textarea
        v-model="input"
        placeholder="Message the game designer…  (Enter to send, Shift+Enter for newline)"
        rows="2"
        @keydown="onKey"
      />
      <button class="primary" :disabled="!input.trim() || !chat.connected || chat.busy" @click="submit">
        Send
      </button>
    </div>
  </div>
</template>
