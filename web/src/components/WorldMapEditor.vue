<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount } from 'vue';
import type { WorldMap, MapNode } from '../types';
import { useChat } from '../stores/chat';
import { useToasts } from '../stores/toasts';

const chat = useChat();
const toasts = useToasts();

const SVG_W = 640;
const SVG_H = 480;
const NODE_R = 16;

const selected = ref<number | null>(null);
const dragging = ref<number | null>(null);
const addingPath = ref<number | null>(null);
const fullscreen = ref(false);
const curvedPaths = ref(true);
const forceLayout = ref(false);
let animFrame = 0;

const wm = computed(() => chat.manifest?.world_map ?? null);

const bgUrl = computed(() => {
  if (!wm.value?.background_image || !chat.manifest) return null;
  const key = wm.value.background_image;
  const file = chat.manifest.assets.sprites[key] ?? key;
  return `/game-assets/${file}`;
});

// --- API ---
let saveTimer: ReturnType<typeof setTimeout> | null = null;
function debouncedSave() {
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(save, 300);
}

async function save() {
  if (!wm.value) return;
  const res = await fetch('/api/world-map', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(wm.value),
  });
  if (!res.ok) toasts.push('err', `save map: ${res.status}`);
}

async function createMap() {
  const res = await fetch('/api/world-map/new', { method: 'POST' });
  if (res.ok) {
    const body = await res.json();
    if (chat.manifest) chat.manifest.world_map = body.world_map;
    toasts.push('ok', 'World map created');
  } else {
    toasts.push('err', `create map: ${res.status}`);
  }
}

// --- Node editing ---
function pathD(a: number, b: number): string {
  if (!wm.value) return '';
  const na = wm.value.nodes[a];
  const nb = wm.value.nodes[b];
  if (!na || !nb) return '';
  if (!curvedPaths.value) {
    return `M ${na.x} ${na.y} L ${nb.x} ${nb.y}`;
  }
  // Quadratic bezier curve — control point offset perpendicular to the line
  const mx = (na.x + nb.x) / 2;
  const my = (na.y + nb.y) / 2;
  const dx = nb.x - na.x;
  const dy = nb.y - na.y;
  const dist = Math.sqrt(dx * dx + dy * dy);
  const offset = dist * 0.2; // curve amount proportional to distance
  // Perpendicular direction
  const px = -dy / dist * offset;
  const py = dx / dist * offset;
  return `M ${na.x} ${na.y} Q ${mx + px} ${my + py} ${nb.x} ${nb.y}`;
}

function nodeColor(i: number): string {
  const n = wm.value!.nodes[i];
  if (i === wm.value!.start_node) return '#f6cd6b'; // gold - start
  if (n.activity_id) return '#7aa2ff'; // blue - activity
  if (n.level_id) return '#5fd07f'; // green - level
  return '#ccc';
}

function addNode(e: MouseEvent) {
  if (!wm.value) return;
  const svg = (e.currentTarget as SVGElement).getBoundingClientRect();
  const x = ((e.clientX - svg.left) / svg.width) * SVG_W;
  const y = ((e.clientY - svg.top) / svg.height) * SVG_H;
  wm.value.nodes.push({
    label: `Node ${wm.value.nodes.length}`,
    x, y,
    level_id: undefined,
    activity_id: undefined,
    initially_unlocked: false,
  });
  selected.value = wm.value.nodes.length - 1;
  debouncedSave();
}

function deleteNode(i: number) {
  if (!wm.value) return;
  wm.value.nodes.splice(i, 1);
  // Fix path indices
  wm.value.paths = wm.value.paths
    .filter(([a, b]) => a !== i && b !== i)
    .map(([a, b]) => [a > i ? a - 1 : a, b > i ? b - 1 : b] as [number, number]);
  if (wm.value.start_node === i) wm.value.start_node = 0;
  else if (wm.value.start_node > i) wm.value.start_node--;
  selected.value = null;
  debouncedSave();
}

function startAddPath(i: number) {
  addingPath.value = i;
}

function finishPath(i: number) {
  if (addingPath.value === null || addingPath.value === i) {
    addingPath.value = null;
    return;
  }
  if (!wm.value) return;
  const a = addingPath.value;
  const exists = wm.value.paths.some(
    ([x, y]) => (x === a && y === i) || (x === i && y === a)
  );
  if (!exists) {
    wm.value.paths.push([a, i]);
    debouncedSave();
  }
  addingPath.value = null;
}

function deletePath(pi: number) {
  if (!wm.value) return;
  wm.value.paths.splice(pi, 1);
  debouncedSave();
}

// --- Drag ---
function onNodeMouseDown(i: number, e: MouseEvent) {
  e.preventDefault();
  if (addingPath.value !== null) {
    finishPath(i);
    return;
  }
  dragging.value = i;
  selected.value = i;
}

function onSvgMouseMove(e: MouseEvent) {
  if (dragging.value === null || !wm.value) return;
  const svg = (e.currentTarget as SVGElement).getBoundingClientRect();
  const x = ((e.clientX - svg.left) / svg.width) * SVG_W;
  const y = ((e.clientY - svg.top) / svg.height) * SVG_H;
  wm.value.nodes[dragging.value].x = Math.max(20, Math.min(SVG_W - 20, x));
  wm.value.nodes[dragging.value].y = Math.max(20, Math.min(SVG_H - 40, y));
}

function onSvgMouseUp() {
  if (dragging.value !== null) {
    debouncedSave();
    dragging.value = null;
  }
}

// --- Force-directed layout ---
function forceStep() {
  if (!wm.value || !forceLayout.value) return;
  const nodes = wm.value.nodes;
  const n = nodes.length;
  if (n < 2) return;
  const forces: { x: number; y: number }[] = nodes.map(() => ({ x: 0, y: 0 }));

  // Repulsion
  for (let i = 0; i < n; i++) {
    for (let j = i + 1; j < n; j++) {
      const dx = nodes[i].x - nodes[j].x;
      const dy = nodes[i].y - nodes[j].y;
      const dist = Math.max(10, Math.sqrt(dx * dx + dy * dy));
      const f = 8000 / (dist * dist);
      const fx = (f * dx) / dist;
      const fy = (f * dy) / dist;
      forces[i].x += fx; forces[i].y += fy;
      forces[j].x -= fx; forces[j].y -= fy;
    }
  }
  // Spring along paths
  for (const [a, b] of wm.value.paths) {
    const dx = nodes[b].x - nodes[a].x;
    const dy = nodes[b].y - nodes[a].y;
    const dist = Math.max(1, Math.sqrt(dx * dx + dy * dy));
    const f = 0.02 * (dist - 120);
    const fx = (f * dx) / dist;
    const fy = (f * dy) / dist;
    forces[a].x += fx; forces[a].y += fy;
    forces[b].x -= fx; forces[b].y -= fy;
  }
  // Gravity
  const cx = SVG_W / 2, cy = SVG_H / 2;
  for (let i = 0; i < n; i++) {
    forces[i].x += (cx - nodes[i].x) * 0.005;
    forces[i].y += (cy - nodes[i].y) * 0.005;
  }
  // Apply
  for (let i = 0; i < n; i++) {
    if (dragging.value === i) continue;
    const fx = Math.max(-5, Math.min(5, forces[i].x));
    const fy = Math.max(-5, Math.min(5, forces[i].y));
    nodes[i].x = Math.max(40, Math.min(SVG_W - 40, nodes[i].x + fx));
    nodes[i].y = Math.max(40, Math.min(SVG_H - 60, nodes[i].y + fy));
  }
}

function toggleForce() {
  forceLayout.value = !forceLayout.value;
  if (forceLayout.value) runForce();
}

function runForce() {
  if (!forceLayout.value) return;
  forceStep();
  animFrame = requestAnimationFrame(runForce);
}

onBeforeUnmount(() => {
  if (animFrame) cancelAnimationFrame(animFrame);
  forceLayout.value = false;
});

const landscapeAssets = computed(() => {
  if (!chat.manifest) return [];
  return Object.entries(chat.manifest.assets.sprites)
    .filter(([k]) => k.startsWith('bg_') || k.includes('landscape') || k.includes('map') || k.includes('world'))
    .map(([k, v]) => ({ key: k, file: v }));
});

function setMapBg(key: string) {
  if (!wm.value) return;
  wm.value.background_image = key || null;
  debouncedSave();
}

// --- Node property changes ---
function updateNodeProp(i: number, key: string, value: any) {
  if (!wm.value) return;
  (wm.value.nodes[i] as any)[key] = value;
  debouncedSave();
}

function setNodeType(i: number, type: 'level' | 'activity') {
  if (!wm.value) return;
  const node = wm.value.nodes[i];
  if (type === 'level') {
    node.level_id = node.level_id || chat.manifest?.mission?.levels?.[0]?.id || '';
    delete (node as any).activity_id;
  } else {
    node.activity_id = node.activity_id || chat.manifest?.activities?.[0]?.id || '';
    delete (node as any).level_id;
  }
  debouncedSave();
}
</script>

<template>
  <div v-if="!wm" class="map-empty">
    <button class="primary" @click="createMap">+ Add World Map</button>
  </div>
  <div v-else class="map-editor" :class="{ fullscreen }">
    <div class="map-toolbar">
      <button :class="{ active: forceLayout }" @click="toggleForce" title="Auto-arrange nodes">
        {{ forceLayout ? 'Stop Layout' : 'Auto Layout' }}
      </button>
      <button :class="{ active: addingPath !== null }" @click="addingPath = addingPath === null ? -1 : null">
        {{ addingPath !== null ? 'Cancel Path' : '+ Path' }}
      </button>
      <button @click="curvedPaths = !curvedPaths">{{ curvedPaths ? 'Straight' : 'Curved' }}</button>
      <select class="bg-select" :value="wm.background_image || ''" @change="setMapBg(($event.target as HTMLSelectElement).value)">
        <option value="">No background</option>
        <option v-for="a in landscapeAssets" :key="a.key" :value="a.key">{{ a.key }}</option>
      </select>
      <span class="muted" v-if="addingPath !== null">Click two nodes to connect</span>
      <span class="spacer"></span>
      <button @click="fullscreen = !fullscreen">{{ fullscreen ? 'Collapse' : 'Expand' }}</button>
    </div>
    <svg
      :viewBox="`0 0 ${SVG_W} ${SVG_H}`"
      class="map-svg"
      @mousemove="onSvgMouseMove"
      @mouseup="onSvgMouseUp"
      @mouseleave="onSvgMouseUp"
      @dblclick="addNode"
    >
      <!-- Background: image if set, otherwise solid color -->
      <rect :width="SVG_W" :height="SVG_H" :fill="wm.background_color || '#2a4a2e'" rx="8" />
      <image
        v-if="bgUrl"
        :href="bgUrl"
        :width="SVG_W" :height="SVG_H"
        preserveAspectRatio="xMidYMid slice"
        rx="8"
        style="opacity: 0.85; pointer-events: none;"
      />

      <!-- Paths (curved or straight) -->
      <path
        v-for="(p, pi) in wm.paths" :key="'p'+pi"
        :d="pathD(p[0], p[1])"
        fill="none"
        stroke="rgba(255,255,255,0.5)" stroke-width="3" stroke-linecap="round"
      />

      <!-- Nodes -->
      <g v-for="(node, i) in wm.nodes" :key="'n'+i"
        :transform="`translate(${node.x},${node.y})`"
        class="map-node"
        :class="{ selected: selected === i, dragging: dragging === i }"
        @mousedown.stop="onNodeMouseDown(i, $event)"
        @click.stop="addingPath !== null ? finishPath(i) : (selected = i)"
      >
        <circle :r="NODE_R" :fill="nodeColor(i)" stroke="#000" stroke-width="2"
          :stroke-dasharray="node.blocking === false ? '4 3' : 'none'" />
        <text v-if="i === wm.start_node" y="5" text-anchor="middle" font-size="14" font-weight="bold" fill="#000">S</text>
        <text v-else-if="node.activity_id" y="5" text-anchor="middle" font-size="12" fill="#000">?</text>
        <text :y="NODE_R + 14" text-anchor="middle" font-size="11" fill="#fff" class="node-label">{{ node.label }}</text>
        <circle v-if="selected === i" :r="NODE_R + 4" fill="none" stroke="#ff0" stroke-width="2" stroke-dasharray="4 2" />
      </g>
    </svg>

    <!-- Selected node properties -->
    <div v-if="selected !== null && wm.nodes[selected]" class="node-props">
      <div class="prop-header">
        <b>Node {{ selected }}</b>
        <button class="ghost small" @click="deleteNode(selected!)" title="Delete node">Delete</button>
        <button class="ghost small" @click="startAddPath(selected!)" title="Add path from this node">+ Path</button>
        <button class="ghost small" @click="wm!.start_node = selected!; debouncedSave()" title="Set as start">Set Start</button>
      </div>
      <label>Label</label>
      <input v-model="wm.nodes[selected].label" @blur="debouncedSave()" />
      <label>Type</label>
      <select :value="wm.nodes[selected].level_id ? 'level' : 'activity'" @change="setNodeType(selected!, ($event.target as HTMLSelectElement).value as any)">
        <option value="level">Side-scroller Level</option>
        <option value="activity">Standalone Activity</option>
      </select>
      <label v-if="wm.nodes[selected].level_id !== undefined">Level</label>
      <select v-if="wm.nodes[selected].level_id !== undefined" v-model="wm.nodes[selected].level_id" @change="debouncedSave()">
        <option v-for="l in chat.manifest?.mission?.levels" :key="l.id" :value="l.id">{{ l.title || l.id }}</option>
      </select>
      <label v-if="wm.nodes[selected].activity_id !== undefined">Activity</label>
      <select v-if="wm.nodes[selected].activity_id !== undefined" v-model="wm.nodes[selected].activity_id" @change="debouncedSave()">
        <option v-for="a in chat.manifest?.activities" :key="a.id" :value="a.id">{{ a.title || a.id }}</option>
      </select>
      <label><input type="checkbox" :checked="wm.nodes[selected].initially_unlocked" @change="updateNodeProp(selected!, 'initially_unlocked', ($event.target as HTMLInputElement).checked)" /> Initially unlocked</label>
      <label><input type="checkbox" :checked="wm.nodes[selected].blocking !== false" @change="updateNodeProp(selected!, 'blocking', ($event.target as HTMLInputElement).checked)" /> Blocking (must complete to progress)</label>

      <div class="path-list" v-if="wm.paths.length">
        <label>Paths</label>
        <div v-for="(p, pi) in wm.paths" :key="pi" class="path-row">
          <span>{{ wm.nodes[p[0]]?.label || p[0] }} &harr; {{ wm.nodes[p[1]]?.label || p[1] }}</span>
          <button class="ghost small" @click="deletePath(pi)">x</button>
        </div>
      </div>
    </div>
    <div class="map-hint">Double-click to add node &middot; Drag to move &middot; Click to select</div>
  </div>
</template>

<style scoped>
.map-empty { padding: 12px; text-align: center; }
.map-editor { display: flex; flex-direction: column; gap: 6px; }
.map-editor.fullscreen {
  position: fixed; inset: 0; z-index: 500; background: var(--bg);
  padding: 16px; overflow: auto;
}
.map-toolbar { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
.map-toolbar button { font-size: 11px; padding: 3px 10px; }
.map-toolbar button.active { background: var(--accent); color: #000; border-color: var(--accent); }
.map-toolbar .spacer { flex: 1; }
.map-toolbar .muted { font-size: 11px; color: var(--muted); }
.map-toolbar .bg-select { font-size: 11px; padding: 2px 6px; max-width: 140px; background: var(--panel); color: var(--text); border: 1px solid var(--border); border-radius: 5px; }
.map-svg {
  width: 100%; aspect-ratio: 640/480; border: 1px solid var(--border);
  border-radius: 8px; cursor: crosshair; user-select: none;
}
.map-node { cursor: grab; }
.map-node.dragging { cursor: grabbing; }
.map-node .node-label { pointer-events: none; }
.node-props {
  display: flex; flex-direction: column; gap: 4px;
  padding: 8px; background: var(--panel-2); border-radius: 8px; border: 1px solid var(--border);
}
.node-props label { font-size: 10px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; margin-top: 4px; }
.node-props input, .node-props select { font-size: 12px; padding: 4px 7px; }
.node-props input[type="checkbox"] { width: auto; margin-right: 6px; }
.prop-header { display: flex; align-items: center; gap: 6px; margin-bottom: 4px; }
.prop-header b { flex: 1; font-size: 13px; }
.small { font-size: 10px; padding: 2px 6px; }
.path-list { margin-top: 6px; }
.path-row { display: flex; align-items: center; gap: 6px; font-size: 11px; color: var(--muted); padding: 2px 0; }
.path-row span { flex: 1; }
.map-hint { font-size: 10px; color: var(--muted); text-align: center; }
</style>
