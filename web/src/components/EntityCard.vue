<script setup lang="ts">
import { ref, watch } from 'vue';
import type { Entity } from '../types';
import { useChat } from '../stores/chat';
import { useToasts } from '../stores/toasts';
import RefinePopover from './RefinePopover.vue';

const props = defineProps<{ entity: Entity; role: 'player' | 'enemy' | 'collectible' }>();
const chat = useChat();
const toasts = useToasts();

const expanded = ref(false);
const saving = ref(false);

// Draft state
const width = ref(0);
const height = ref(0);
const hp = ref(0);
const damage = ref(0);
// Behavior fields (varies by kind)
const bSpeed = ref(0);
const bRange = ref(0);
const bJumpVel = ref(0);
const bMoveSpeed = ref(0);
const bAggroRange = ref(0);
const bScore = ref(0);

function syncFromProp() {
  const e = props.entity;
  width.value = e.width;
  height.value = e.height;
  hp.value = e.hp ?? 0;
  damage.value = e.damage ?? 0;
  const b = e.behavior as any;
  bSpeed.value = b?.speed ?? 0;
  bRange.value = b?.range ?? 0;
  bJumpVel.value = b?.jump_velocity ?? 0;
  bMoveSpeed.value = b?.move_speed ?? 0;
  bAggroRange.value = b?.aggro_range ?? 0;
  bScore.value = b?.score ?? 0;
}
watch(() => props.entity, syncFromProp, { immediate: true, deep: true });

const behaviorKind = ref('');
watch(() => props.entity.behavior, (b: any) => {
  behaviorKind.value = b?.kind ?? '';
}, { immediate: true, deep: true });

function spriteUrl(): string | null {
  if (!chat.manifest) return null;
  const file = chat.manifest.assets.sprites[props.entity.sprite] ?? props.entity.sprite;
  return `/game-assets/${file}`;
}

async function patch(body: any) {
  saving.value = true;
  try {
    const res = await fetch(`/api/entity/${encodeURIComponent(props.entity.id)}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
    if (!res.ok) { toasts.push('err', `update entity: ${res.status}`); return; }
    // Optimistic local merge
    if (chat.manifest) {
      const target = props.role === 'player'
        ? chat.manifest.player
        : (chat.manifest.enemies.find(e => e.id === props.entity.id)
          ?? chat.manifest.collectibles.find(e => e.id === props.entity.id));
      if (target) Object.assign(target as any, body);
    }
  } finally {
    saving.value = false;
  }
}

function commitDimensions() {
  const w = Number(width.value); const h = Number(height.value);
  if (w !== props.entity.width || h !== props.entity.height) {
    patch({ width: w, height: h });
  }
}
function commitStats() {
  const h = Number(hp.value); const d = Number(damage.value);
  if (h !== (props.entity.hp ?? 0) || d !== (props.entity.damage ?? 0)) {
    patch({ hp: h, damage: d });
  }
}
function commitBehavior() {
  const b = props.entity.behavior as any;
  const kind = b?.kind;
  let body: any = { kind };
  if (kind === 'player') body = { kind, jump_velocity: Number(bJumpVel.value), move_speed: Number(bMoveSpeed.value) };
  else if (kind === 'patrol') body = { kind, speed: Number(bSpeed.value), range: Number(bRange.value) };
  else if (kind === 'chase') body = { kind, speed: Number(bSpeed.value), aggro_range: Number(bAggroRange.value) };
  else if (kind === 'pickup') body = { kind, score: Number(bScore.value) };
  else return;
  patch({ behavior: body });
}
</script>

<template>
  <div class="entity-card">
    <div class="entity-head" @click="expanded = !expanded">
      <img v-if="spriteUrl()" class="sprite-thumb" :src="spriteUrl()!" :alt="entity.id" />
      <span class="entity-name">{{ entity.id }}</span>
      <span class="entity-role">{{ role }}</span>
      <RefinePopover
        :label="`this ${role}`"
        :subject="role === 'player' ? `the player '${entity.id}'` : `the ${role} '${entity.id}'`"
      />
    </div>
    <template v-if="expanded">
      <div class="entity-fields">
        <div>
          <label>Width</label>
          <input type="number" v-model.number="width" @blur="commitDimensions" @keydown.enter="commitDimensions" />
        </div>
        <div>
          <label>Height</label>
          <input type="number" v-model.number="height" @blur="commitDimensions" @keydown.enter="commitDimensions" />
        </div>
        <div>
          <label>HP</label>
          <input type="number" v-model.number="hp" @blur="commitStats" @keydown.enter="commitStats" />
        </div>
        <div>
          <label>Damage</label>
          <input type="number" v-model.number="damage" @blur="commitStats" @keydown.enter="commitStats" />
        </div>
      </div>
      <div class="behavior-section" v-if="behaviorKind">
        <label>Behavior: {{ behaviorKind }}</label>
        <div class="behavior-fields">
          <template v-if="behaviorKind === 'player'">
            <div><label>Jump velocity</label><input type="number" v-model.number="bJumpVel" @blur="commitBehavior" /></div>
            <div><label>Move speed</label><input type="number" v-model.number="bMoveSpeed" @blur="commitBehavior" /></div>
          </template>
          <template v-if="behaviorKind === 'patrol'">
            <div><label>Speed</label><input type="number" v-model.number="bSpeed" @blur="commitBehavior" /></div>
            <div><label>Range</label><input type="number" step="0.5" v-model.number="bRange" @blur="commitBehavior" /></div>
          </template>
          <template v-if="behaviorKind === 'chase'">
            <div><label>Speed</label><input type="number" v-model.number="bSpeed" @blur="commitBehavior" /></div>
            <div><label>Aggro range</label><input type="number" v-model.number="bAggroRange" @blur="commitBehavior" /></div>
          </template>
          <template v-if="behaviorKind === 'pickup'">
            <div><label>Score</label><input type="number" v-model.number="bScore" @blur="commitBehavior" /></div>
          </template>
        </div>
      </div>
      <div v-if="saving" class="saving">saving...</div>
    </template>
  </div>
</template>
