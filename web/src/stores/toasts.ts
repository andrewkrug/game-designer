import { defineStore } from 'pinia';
import { ref } from 'vue';

export type ToastKind = 'ok' | 'err' | 'info';
export interface Toast { id: number; kind: ToastKind; text: string }

export const useToasts = defineStore('toasts', () => {
  const items = ref<Toast[]>([]);
  let next = 1;

  function push(kind: ToastKind, text: string, ttl = 3500) {
    const id = next++;
    items.value.push({ id, kind, text });
    setTimeout(() => {
      items.value = items.value.filter(t => t.id !== id);
    }, ttl);
  }
  return { items, push };
});
