<script setup lang="ts">
import { ref, watch } from 'vue';
defineProps<{ open: boolean; built: boolean }>();
const emit = defineEmits<{ (e: 'close'): void }>();

// Cache-bust each time the overlay opens so we pick up fresh dist/.
const src = ref('');
watch(
  () => (arguments as any),
  () => {},
);
function reload() { src.value = `/preview/?t=${Date.now()}`; }
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="preview-backdrop" @click.self="emit('close')">
      <div class="preview-window">
        <div class="preview-bar">
          <span>Preview</span>
          <span class="spacer"></span>
          <button @click="reload">Reload</button>
          <button @click="emit('close')">Close</button>
        </div>
        <iframe v-if="built" :src="src || '/preview/'" @load="(e) => { if (!src) src = '/preview/' }"></iframe>
        <div v-else class="preview-empty">
          Click <b>Build dist/</b> first to generate the game.
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.preview-backdrop {
  position: fixed; inset: 0; background: rgba(0,0,0,0.6);
  display: flex; align-items: center; justify-content: center; z-index: 100;
}
.preview-window {
  width: 880px; height: 620px; max-width: 95vw; max-height: 90vh;
  background: var(--panel); border: 1px solid var(--border); border-radius: 10px;
  display: flex; flex-direction: column; overflow: hidden;
}
.preview-bar {
  display: flex; align-items: center; gap: 8px; padding: 8px 12px;
  border-bottom: 1px solid var(--border); background: var(--panel-2);
  font-size: 13px;
}
.preview-bar .spacer { flex: 1; }
iframe { flex: 1; border: 0; background: #000; }
.preview-empty { flex: 1; display: flex; align-items: center; justify-content: center; color: var(--muted); }
</style>
