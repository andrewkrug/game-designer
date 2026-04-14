<script setup lang="ts">
import { ref, computed, watch } from 'vue';
import type { Tooltip } from '../types';

const props = defineProps<{
  tooltips: Tooltip[];
  url: string;
}>();
const emit = defineEmits<{
  (e: 'update', tooltips: Tooltip[]): void;
}>();

const selected = ref<number | null>(null);
const dragging = ref<'move' | 'resize' | null>(null);
const dragStart = ref({ x: 0, y: 0, ox: 0, oy: 0, ow: 0, oh: 0 });
const fullscreen = ref(false);
const iframeLoaded = ref(false);
const containerRef = ref<HTMLElement | null>(null);

function localTooltips(): Tooltip[] {
  return props.tooltips || [];
}

function emitUpdate() {
  emit('update', localTooltips());
}

function addTooltip() {
  const t: Tooltip = {
    text: 'New tooltip',
    x: 20, y: 20, width: 30, height: 15,
    orientation: 'horizontal',
  };
  props.tooltips.push(t);
  selected.value = props.tooltips.length - 1;
  emitUpdate();
}

function removeTooltip(i: number) {
  props.tooltips.splice(i, 1);
  selected.value = null;
  emitUpdate();
}

function toPixels(el: HTMLElement, t: Tooltip) {
  const w = el.clientWidth;
  const h = el.clientHeight;
  return {
    left: (t.x / 100) * w,
    top: (t.y / 100) * h,
    width: (t.width / 100) * w,
    height: (t.height / 100) * h,
  };
}

function fromPixels(el: HTMLElement, px: { left: number; top: number; width: number; height: number }): Partial<Tooltip> {
  const w = el.clientWidth;
  const h = el.clientHeight;
  return {
    x: Math.max(0, Math.min(100, (px.left / w) * 100)),
    y: Math.max(0, Math.min(100, (px.top / h) * 100)),
    width: Math.max(2, Math.min(100, (px.width / w) * 100)),
    height: Math.max(2, Math.min(100, (px.height / h) * 100)),
  };
}

function onMouseDown(i: number, mode: 'move' | 'resize', e: MouseEvent) {
  e.preventDefault();
  e.stopPropagation();
  selected.value = i;
  dragging.value = mode;
  const el = containerRef.value;
  if (!el) return;
  const t = props.tooltips[i];
  const px = toPixels(el, t);
  dragStart.value = { x: e.clientX, y: e.clientY, ox: px.left, oy: px.top, ow: px.width, oh: px.height };
}

function onMouseMove(e: MouseEvent) {
  if (dragging.value === null || selected.value === null) return;
  const el = containerRef.value;
  if (!el) return;
  const dx = e.clientX - dragStart.value.x;
  const dy = e.clientY - dragStart.value.y;
  const t = props.tooltips[selected.value];

  if (dragging.value === 'move') {
    const upd = fromPixels(el, {
      left: dragStart.value.ox + dx,
      top: dragStart.value.oy + dy,
      width: dragStart.value.ow,
      height: dragStart.value.oh,
    });
    t.x = upd.x!; t.y = upd.y!;
  } else {
    const upd = fromPixels(el, {
      left: dragStart.value.ox,
      top: dragStart.value.oy,
      width: Math.max(20, dragStart.value.ow + dx),
      height: Math.max(20, dragStart.value.oh + dy),
    });
    t.width = upd.width!; t.height = upd.height!;
  }
}

function onMouseUp() {
  if (dragging.value !== null) {
    dragging.value = null;
    emitUpdate();
  }
}
</script>

<template>
  <div class="tooltip-editor" :class="{ fullscreen }">
    <div class="te-toolbar">
      <button class="primary small" @click="addTooltip">+ Tooltip</button>
      <span class="muted">{{ localTooltips().length }} tooltip{{ localTooltips().length !== 1 ? 's' : '' }}</span>
      <span class="spacer"></span>
      <button @click="fullscreen = !fullscreen">{{ fullscreen ? 'Collapse' : 'Expand' }}</button>
    </div>

    <div
      class="te-preview"
      ref="containerRef"
      @mousemove="onMouseMove"
      @mouseup="onMouseUp"
      @mouseleave="onMouseUp"
    >
      <iframe
        class="te-iframe"
        :src="url"
        sandbox="allow-same-origin allow-scripts"
        @load="iframeLoaded = true"
      />

      <!-- Tooltip rectangles -->
      <div
        v-for="(t, i) in localTooltips()" :key="i"
        class="te-rect"
        :class="{ selected: selected === i, vertical: t.orientation === 'vertical' }"
        :style="{
          left: t.x + '%', top: t.y + '%',
          width: t.width + '%', height: t.height + '%',
        }"
        @mousedown.stop="onMouseDown(i, 'move', $event)"
      >
        <span class="te-rect-label">{{ i + 1 }}</span>
        <!-- Resize handle (bottom-right corner) -->
        <div class="te-resize" @mousedown.stop="onMouseDown(i, 'resize', $event)" />
      </div>
    </div>

    <!-- Selected tooltip properties -->
    <div v-if="selected !== null && localTooltips()[selected]" class="te-props">
      <div class="te-prop-header">
        <b>Tooltip {{ selected + 1 }}</b>
        <button class="ghost small" @click="removeTooltip(selected!)">Delete</button>
      </div>
      <label>Description</label>
      <textarea
        rows="2"
        v-model="localTooltips()[selected].text"
        @blur="emitUpdate()"
        placeholder="What should the player notice here?"
      />
      <div class="te-row">
        <div>
          <label>X %</label>
          <input type="number" v-model.number="localTooltips()[selected].x" @blur="emitUpdate()" step="1" min="0" max="100" />
        </div>
        <div>
          <label>Y %</label>
          <input type="number" v-model.number="localTooltips()[selected].y" @blur="emitUpdate()" step="1" min="0" max="100" />
        </div>
        <div>
          <label>W %</label>
          <input type="number" v-model.number="localTooltips()[selected].width" @blur="emitUpdate()" step="1" min="2" max="100" />
        </div>
        <div>
          <label>H %</label>
          <input type="number" v-model.number="localTooltips()[selected].height" @blur="emitUpdate()" step="1" min="2" max="100" />
        </div>
      </div>
      <label>Orientation</label>
      <select v-model="localTooltips()[selected].orientation" @change="emitUpdate()">
        <option value="horizontal">Horizontal (solid border)</option>
        <option value="vertical">Vertical (dashed border)</option>
      </select>
    </div>

    <div class="te-hint">Drag to move · Corner handle to resize · Click to select</div>
  </div>
</template>

<style scoped>
.tooltip-editor { display: flex; flex-direction: column; gap: 6px; }
.tooltip-editor.fullscreen {
  position: fixed; inset: 0; z-index: 600; background: var(--bg);
  padding: 16px; overflow: auto;
}
.te-toolbar { display: flex; gap: 6px; align-items: center; }
.te-toolbar .muted { font-size: 11px; color: var(--muted); }
.te-toolbar .spacer { flex: 1; }
.te-toolbar button { font-size: 11px; padding: 3px 10px; }
.small { font-size: 10px; padding: 2px 6px; }

.te-preview {
  position: relative; width: 100%; aspect-ratio: 16/10;
  border: 1px solid var(--border); border-radius: 8px; overflow: hidden;
  background: #fff;
}
.te-iframe {
  width: 100%; height: 100%; border: none; pointer-events: none;
}
.te-rect {
  position: absolute; border: 2px solid #ff0; border-radius: 4px;
  background: rgba(255, 255, 0, 0.1); cursor: grab;
  transition: border-color 120ms;
}
.te-rect.selected { border-color: #0f0; border-width: 3px; background: rgba(0, 255, 0, 0.1); }
.te-rect.vertical { border-style: dashed; }
.te-rect-label {
  position: absolute; top: -1px; left: -1px; font-size: 10px; font-weight: 700;
  background: #ff0; color: #000; padding: 0 4px; border-radius: 0 0 4px 0;
  line-height: 16px;
}
.te-rect.selected .te-rect-label { background: #0f0; }
.te-resize {
  position: absolute; right: -4px; bottom: -4px; width: 12px; height: 12px;
  background: #ff0; border: 1px solid #000; border-radius: 2px; cursor: se-resize;
}
.te-rect.selected .te-resize { background: #0f0; }

.te-props {
  display: flex; flex-direction: column; gap: 4px;
  padding: 8px; background: var(--panel-2); border-radius: 8px; border: 1px solid var(--border);
}
.te-props label { font-size: 10px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; margin-top: 2px; }
.te-props input, .te-props select, .te-props textarea { font-size: 12px; padding: 4px 7px; }
.te-prop-header { display: flex; align-items: center; gap: 6px; }
.te-prop-header b { flex: 1; font-size: 13px; }
.te-row { display: grid; grid-template-columns: repeat(4, 1fr); gap: 4px; }
.te-row input { width: 100%; }
.te-hint { font-size: 10px; color: var(--muted); text-align: center; }
</style>
