<script setup lang="ts">
import type { ChatMsg, AssistantBlock } from '../types';
defineProps<{ msg: ChatMsg }>();

function toolLabel(b: Extract<AssistantBlock, { kind: 'tool' }>) {
  const save = b.input?.save_as ? ` save_as="${b.input.save_as}"` : '';
  return `${b.name}${save}`;
}
</script>

<template>
  <div class="message" :class="msg.kind">
    <div v-if="msg.kind === 'assistant'" class="avatar">AI</div>
    <div class="body">
      <div class="who">{{ msg.kind === 'user' ? 'you' : 'designer' }}</div>
    <template v-if="msg.kind === 'user'">
      <div class="bubble">{{ msg.text }}</div>
    </template>
    <template v-else>
      <div class="bubble">
        <template v-for="(b, i) in msg.blocks" :key="i">
          <div v-if="b.kind === 'text'">{{ b.text }}</div>
          <div v-else-if="b.kind === 'thinking'" class="thinking">💭 {{ b.text }}</div>
          <div v-else-if="b.kind === 'tool'">
            <div class="tool-card" :class="b.status">
              <span v-if="b.status === 'running'" class="spinner"></span>
              <span v-else>{{ b.status === 'done' ? '✓' : '✗' }}</span>
              <span>{{ toolLabel(b) }}</span>
            </div>
            <div v-if="b.artifact && (b.artifact.endsWith('.png') || b.artifact.endsWith('.jpg') || b.artifact.endsWith('.jpeg'))" class="inline-artifact">
              <img :src="`/game-assets/${b.artifact}`" :alt="b.artifact" />
              <span style="font-family: ui-monospace, monospace; font-size: 12px;">{{ b.artifact }}</span>
            </div>
            <div v-else-if="b.artifact && (b.artifact.endsWith('.mp3') || b.artifact.endsWith('.wav') || b.artifact.endsWith('.ogg'))" class="inline-artifact">
              <audio :src="`/game-assets/${b.artifact}`" controls style="width: 240px;" />
              <span style="font-family: ui-monospace, monospace; font-size: 12px;">{{ b.artifact }}</span>
            </div>
          </div>
        </template>
      </div>
    </template>
    </div>
    <div v-if="msg.kind === 'user'" class="avatar">U</div>
  </div>
</template>
