import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import type { AgentEvent, ChatMsg, GameManifest, AssistantBlock } from '../types';
import { useToasts } from './toasts';

export const useChat = defineStore('chat', () => {
  const messages = ref<ChatMsg[]>([]);
  const manifest = ref<GameManifest | null>(null);
  const connected = ref(false);
  const busy = ref(false);
  const error = ref<string | null>(null);

  const ws = ref<WebSocket | null>(null);

  const artifacts = computed(() => {
    if (!manifest.value) return [];
    const out: Array<{ key: string; url: string }> = [];
    for (const [k, v] of Object.entries(manifest.value.assets.sprites)) {
      out.push({ key: k, url: `/game-assets/${v}` });
    }
    return out;
  });

  function connect() {
    if (ws.value) return;
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const sock = new WebSocket(`${proto}://${location.host}/ws/chat`);
    sock.addEventListener('open', () => { connected.value = true; error.value = null; });
    sock.addEventListener('close', () => { connected.value = false; ws.value = null; });
    sock.addEventListener('error', () => { error.value = 'connection failed'; });
    sock.addEventListener('message', (e) => {
      let m: any;
      try { m = JSON.parse(e.data as string); } catch { return; }
      handleServerMsg(m);
    });
    ws.value = sock;
  }

  function handleServerMsg(m: any) {
    if (m.type === 'connected') return;
    const toasts = useToasts();
    if (m.type === 'build_ok') {
      toasts.push('ok', `Built into ${m.out}`);
      built.value = true;
      return;
    }
    if (m.type === 'build_err') {
      toasts.push('err', `Build failed: ${m.message}`);
      return;
    }
    if (m.type === 'event') {
      // The inner agent event is flattened alongside `type: 'event'`.
      applyAgentEvent(m as any as { type: 'event' } & AgentEvent);
      return;
    }
  }

  function applyAgentEvent(m: { type: 'event' } & AgentEvent) {
    // The Rust side uses serde tag-per-variant; axum serializes as
    // {"type":"event","Event":{"type":"..."}}? No — we re-serialize via
    // ServerMsg::Event(AgentEvent) which yields { "type":"event", ...flattened }.
    // But our actual shape is: { "type":"event" } containing AgentEvent payload.
    // For robustness: look for an `event` key OR the flattened inner type.
    const inner = (m as any).event ?? m;
    const ev = inner as AgentEvent;
    switch (ev.type) {
      case 'turn_start': busy.value = true; ensureAssistant(); break;
      case 'assistant_text':
        appendBlock({ kind: 'text', text: ev.text });
        break;
      case 'thinking':
        appendBlock({ kind: 'thinking', text: ev.text });
        break;
      case 'tool_use_start':
        appendBlock({ kind: 'tool', id: ev.id, name: ev.name, input: ev.input, status: 'running' });
        break;
      case 'tool_use_result': {
        const block = findTool(ev.id);
        if (block) {
          block.status = ev.is_error ? 'err' : 'done';
          block.resultSummary = summarizeToolResult(ev.content);
          const art = extractFilename(ev.content);
          if (art) block.artifact = art;
        }
        break;
      }
      case 'manifest_update':
        manifest.value = ev.manifest;
        break;
      case 'error':
        error.value = ev.message;
        appendBlock({ kind: 'text', text: `⚠ ${ev.message}` });
        break;
      case 'turn_end':
        busy.value = false;
        break;
    }
  }

  function ensureAssistant() {
    const last = messages.value[messages.value.length - 1];
    if (!last || last.kind !== 'assistant') {
      messages.value.push({ kind: 'assistant', blocks: [] });
    }
  }
  function appendBlock(b: AssistantBlock) {
    ensureAssistant();
    const last = messages.value[messages.value.length - 1] as any;
    last.blocks.push(b);
  }
  function findTool(id: string) {
    for (let i = messages.value.length - 1; i >= 0; i--) {
      const msg = messages.value[i];
      if (msg.kind !== 'assistant') continue;
      for (const b of msg.blocks) {
        if (b.kind === 'tool' && b.id === id) return b;
      }
    }
    return null;
  }

  function sendUser(text: string) {
    if (!ws.value || !connected.value) return;
    messages.value.push({ kind: 'user', text });
    ws.value.send(JSON.stringify({ type: 'user_message', text }));
  }

  const built = ref(false);
  function build() {
    if (!ws.value || !connected.value) return;
    ws.value.send(JSON.stringify({ type: 'build' }));
  }

  function pushSystem(text: string) {
    messages.value.push({ kind: 'assistant', blocks: [{ kind: 'text', text }] });
  }

  function setBuilt(v: boolean) { built.value = v; }
  return { messages, manifest, connected, busy, error, artifacts, built, connect, sendUser, build, setBuilt };
});

function summarizeToolResult(content: string): string {
  // Content comes back as a JSON-encoded object whose `content[]` contains
  // text blocks. Render just the first meaningful text line.
  try {
    const obj = JSON.parse(content);
    if (Array.isArray(obj.content)) {
      for (const c of obj.content) {
        if (c?.type === 'text' && typeof c.text === 'string') return c.text.slice(0, 160);
      }
    }
  } catch {}
  return content.slice(0, 160);
}

function extractFilename(content: string): string | undefined {
  const s = summarizeToolResult(content);
  const m = s.match(/([\w_-]+\.(?:png|jpg|jpeg|mp3|wav|ogg))/i);
  return m ? m[1] : undefined;
}
