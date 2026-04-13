<script setup lang="ts">
import { useToasts } from '../stores/toasts';
const t = useToasts();
</script>

<template>
  <div class="toasts">
    <div v-for="x in t.items" :key="x.id" class="toast" :class="x.kind">{{ x.text }}</div>
  </div>
</template>
