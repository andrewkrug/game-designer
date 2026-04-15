<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { useChat } from './stores/chat';
import ChatPane from './components/ChatPane.vue';
import Sidebar from './components/Sidebar.vue';
import PreviewOverlay from './components/PreviewOverlay.vue';
import Toasts from './components/Toasts.vue';
import GameLibrary from './components/GameLibrary.vue';

const chat = useChat();
const chatCollapsed = ref(false);
const rebuilding = ref(false);
// Show the library landing until the creator picks a game or says skip.
const showLibrary = ref(true);
onMounted(() => chat.connect());

async function rebuild() {
  rebuilding.value = true;
  try {
    // Build dist/ (applies JPEG→PNG, bg removal, SFX trim, runtime copy)
    const buildRes = await fetch('/api/build', { method: 'POST' });
    if (!buildRes.ok) return;
    chat.setBuilt(true);
    // Save to library
    await fetch('/api/library/save', { method: 'POST' });
  } finally {
    rebuilding.value = false;
  }
}

async function launchPreview() {
  const res = await fetch('/api/preview/launch', { method: 'POST' });
  if (!res.ok) {
    // Fallback: open the preview path directly
    window.open('/preview/', '_blank');
  }
}

async function saveToLibrary() {
  const res = await fetch('/api/library/save', { method: 'POST' });
  if (res.ok) showLibrary.value = true;
}
</script>

<template>
  <GameLibrary v-if="showLibrary" @opened="showLibrary = false" />
  <div v-else class="layout" :class="{ 'chat-collapsed': chatCollapsed }">
    <div class="header">
      <span class="logo">G</span>
      <span class="title">
        Game Designer
        <span v-if="chat.manifest" class="game-name">
          {{ chat.manifest.name || chat.manifest.title || 'untitled' }}
          <span class="version">v{{ chat.manifest.version || '0.1.0' }}</span>
        </span>
      </span>
      <span class="spacer"></span>
      <span
        class="status"
        :class="chat.error ? 'err' : chat.busy ? 'busy' : chat.connected ? 'ok' : ''"
      >
        <span class="dot"></span>
        {{ chat.error ? chat.error : chat.busy ? 'thinking…' : chat.connected ? 'connected' : 'connecting…' }}
      </span>
      <button class="toggle-chat" @click="chatCollapsed = !chatCollapsed" :title="chatCollapsed ? 'Show chat' : 'Hide chat'">
        <span class="arrow" :class="{ collapsed: chatCollapsed }">&#x25C0;</span>
        {{ chatCollapsed ? 'Chat' : 'Hide Chat' }}
      </button>
      <button @click="showLibrary = true" title="Back to library">Library</button>
      <button @click="saveToLibrary" :disabled="!chat.manifest" title="Snapshot current game into library">
        Save
      </button>
      <button
        :disabled="!chat.manifest || rebuilding"
        @click="rebuild"
        title="Quick rebuild: apply pipeline fixes (bg removal, SFX trim) + save to library"
      >
        {{ rebuilding ? 'Rebuilding...' : 'Rebuild' }}
      </button>
      <button :disabled="!chat.built" @click="launchPreview" title="Launch game in a new browser window">
        Preview
      </button>
      <button
        class="primary"
        :disabled="!chat.manifest || chat.busy"
        @click="chat.build()"
      >
        Build dist/
      </button>
    </div>
    <ChatPane />
    <Sidebar />
    <Toasts />
  </div>
</template>
