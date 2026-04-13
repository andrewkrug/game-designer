<script setup lang="ts">
import { useChat } from '../stores/chat';
import MetaEditor from './MetaEditor.vue';
import RefinePopover from './RefinePopover.vue';
import LevelCard from './LevelCard.vue';
import IcmPanel from './IcmPanel.vue';
const chat = useChat();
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
      <div class="char-row" v-if="chat.manifest.player">
        <b>{{ chat.manifest.player.id }}</b>
        <span class="muted">· player</span>
        <span class="grow"></span>
        <RefinePopover label="the player sprite" :subject="`the player '${chat.manifest.player.id}' sprite '${chat.manifest.player.sprite}'`" />
      </div>
      <div class="char-row" v-for="e in chat.manifest.enemies" :key="e.id">
        <b>{{ e.id }}</b>
        <span class="muted">· enemy</span>
        <span class="grow"></span>
        <RefinePopover label="this enemy" :subject="`the enemy '${e.id}'`" />
      </div>
      <div class="char-row" v-for="e in chat.manifest.collectibles" :key="e.id">
        <b>{{ e.id }}</b>
        <span class="muted">· pickup</span>
        <span class="grow"></span>
        <RefinePopover label="this pickup" :subject="`the collectible '${e.id}'`" />
      </div>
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
    <section v-if="chat.manifest?.sfx">
      <h3>Sound effects</h3>
      <div v-for="[k, v] in Object.entries(chat.manifest.sfx).filter(([, v]) => !!v)" :key="k" class="char-row">
        <b>{{ k }}</b>
        <span class="muted">· {{ v }}</span>
        <span class="grow"></span>
        <RefinePopover label="this sound effect" :subject="`the sfx '${k}' (${v})`" />
      </div>
    </section>
    <section v-if="chat.manifest && chat.manifest.activities.length">
      <h3>Activities</h3>
      <div class="char-row" v-for="a in chat.manifest.activities" :key="a.id">
        <b>{{ a.id }}</b>
        <span class="muted">· {{ a.kind?.type || a.kind?.mode || '' }}</span>
        <span class="grow"></span>
        <RefinePopover label="this activity" :subject="`activity '${a.id}' (${a.title})`" />
      </div>
    </section>
    <section v-if="!chat.manifest">
      <h3>Preview</h3>
      <div style="color: var(--muted); font-size: 13px;">
        No game yet. Start chatting — sprites and manifest will appear here as the designer generates them.
      </div>
    </section>
  </aside>
</template>
