<script setup lang="ts">
import { ref } from 'vue';
import { useChat } from '../stores/chat';
import MetaEditor from './MetaEditor.vue';
import RefinePopover from './RefinePopover.vue';
import LevelCard from './LevelCard.vue';
import EntityCard from './EntityCard.vue';
import ActivityCard from './ActivityCard.vue';
import WorldMapEditor from './WorldMapEditor.vue';
import IcmPanel from './IcmPanel.vue';
const chat = useChat();

const playingAudio = ref<string | null>(null);
let currentAudio: HTMLAudioElement | null = null;

function toggleAudio(assetKey: string, filename: string) {
  if (playingAudio.value === assetKey) {
    currentAudio?.pause();
    currentAudio = null;
    playingAudio.value = null;
    return;
  }
  currentAudio?.pause();
  currentAudio = new Audio(`/game-assets/${filename}`);
  currentAudio.volume = 0.5;
  playingAudio.value = assetKey;
  currentAudio.play();
  currentAudio.addEventListener('ended', () => {
    if (playingAudio.value === assetKey) playingAudio.value = null;
    currentAudio = null;
  });
}
</script>

<template>
  <aside class="sidebar">
    <section>
      <MetaEditor />
    </section>
    <IcmPanel />
    <section v-if="chat.manifest" class="manifest-summary">
      <h3>Content</h3>
      <div class="row"><span>player</span><b>{{ chat.manifest.player.id }}</b></div>
      <div class="row"><span>enemies</span><b>{{ chat.manifest.enemies.length }}</b></div>
      <div class="row"><span>collectibles</span><b>{{ chat.manifest.collectibles.length }}</b></div>
      <div class="row"><span>activities</span><b>{{ chat.manifest.activities.length }}</b></div>
      <div class="row"><span>levels</span><b>{{ chat.manifest.mission?.levels?.length ?? 0 }}</b></div>
      <div class="row"><span>sprites</span><b>{{ Object.keys(chat.manifest.assets.sprites).length }}</b></div>
      <div class="row"><span>audio</span><b>{{ Object.keys(chat.manifest.assets.audio).length }}</b></div>
    </section>
    <section v-if="chat.manifest">
      <h3>Characters</h3>
      <EntityCard v-if="chat.manifest.player" :entity="chat.manifest.player" role="player" />
      <EntityCard v-for="e in chat.manifest.enemies" :key="e.id" :entity="e" role="enemy" />
      <EntityCard v-for="e in chat.manifest.collectibles" :key="e.id" :entity="e" role="collectible" />
    </section>
    <section v-if="chat.artifacts.length">
      <h3>Sprites</h3>
      <div class="asset-grid">
        <div class="asset" v-for="a in chat.artifacts" :key="a.key">
          <img :src="a.url" :alt="a.key" />
          <span>{{ a.key }}</span>
          <RefinePopover label="this sprite" :subject="`the sprite '${a.key}' (file ${a.key})`" />
        </div>
      </div>
    </section>
    <section v-if="chat.manifest?.mission">
      <h3>Mission</h3>
      <div style="font-weight: 600; font-size: 13px; margin-bottom: 2px;">{{ chat.manifest.mission.title }}</div>
      <div style="color: var(--muted); font-size: 12px; margin-bottom: 8px;">{{ chat.manifest.mission.description }}</div>
      <LevelCard v-for="(lvl, i) in chat.manifest.mission.levels" :key="lvl.id" :level="lvl" :index="i" />
    </section>
    <section v-if="chat.manifest">
      <h3>World Map</h3>
      <WorldMapEditor />
    </section>
    <section v-if="chat.manifest?.sfx">
      <h3>Sound effects</h3>
      <div v-for="[k, v] in Object.entries(chat.manifest.sfx).filter(([, v]) => !!v)" :key="k" class="char-row">
        <button
          v-if="chat.manifest.assets.audio[v as string]"
          class="play-btn"
          :class="{ playing: playingAudio === v }"
          @click="toggleAudio(v as string, chat.manifest!.assets.audio[v as string])"
          :title="playingAudio === v ? 'Stop' : 'Play'"
        >{{ playingAudio === v ? '&#9632;' : '&#9654;' }}</button>
        <b>{{ k }}</b>
        <span class="muted">· {{ v }}</span>
        <span class="grow"></span>
        <RefinePopover label="this sound effect" :subject="`the sfx '${k}' (${v})`" />
      </div>
    </section>
    <section v-if="chat.manifest && Object.keys(chat.manifest.assets.audio).length">
      <h3>Audio tracks</h3>
      <div v-for="[k, v] in Object.entries(chat.manifest.assets.audio)" :key="k" class="char-row">
        <button
          class="play-btn"
          :class="{ playing: playingAudio === k }"
          @click="toggleAudio(k, v)"
          :title="playingAudio === k ? 'Stop' : 'Play'"
        >{{ playingAudio === k ? '&#9632;' : '&#9654;' }}</button>
        <b>{{ k }}</b>
        <span class="muted">· {{ v }}</span>
        <span class="grow"></span>
        <RefinePopover label="this audio" :subject="`the audio track '${k}' (${v})`" />
      </div>
    </section>
    <section v-if="chat.manifest && chat.manifest.activities.length">
      <h3>Activities</h3>
      <ActivityCard v-for="a in chat.manifest.activities" :key="a.id" :activity="a" />
    </section>
    <section v-if="!chat.manifest">
      <h3>Preview</h3>
      <div style="color: var(--muted); font-size: 13px;">
        No game yet. Start chatting — sprites and manifest will appear here as the designer generates them.
      </div>
    </section>
  </aside>
</template>
