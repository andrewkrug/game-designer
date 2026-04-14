<script setup lang="ts">
import { ref, watch, computed } from 'vue';
import { useChat } from '../stores/chat';
import { useToasts } from '../stores/toasts';
import RefinePopover from './RefinePopover.vue';
import ExpandableTextarea from './ExpandableTextarea.vue';
import TooltipEditor from './TooltipEditor.vue';

const props = defineProps<{ activity: any }>();
const chat = useChat();
const toasts = useToasts();

const expanded = ref(false);
const saving = ref(false);

const title = ref('');
const body = ref('');       // learn
const question = ref('');   // ask
const explanation = ref('');// ask
const correct = ref(0);     // ask
const options = ref<string[]>([]);  // ask
const rewardScore = ref(0); // ask / do
const description = ref(''); // do
const caption = ref('');     // see
const url = ref('');         // see (url mode)
const image = ref('');       // see (image mode)

const kind = computed(() => props.activity?.kind?.type ?? '');
const seeMode = computed(() => props.activity?.kind?.mode ?? '');

function syncFromProp() {
  const a = props.activity;
  if (!a) return;
  title.value = a.title ?? '';
  const k = a.kind ?? {};
  body.value = k.body ?? '';
  question.value = k.question ?? '';
  explanation.value = k.explanation ?? '';
  correct.value = k.correct ?? 0;
  options.value = k.options ? [...k.options] : [];
  rewardScore.value = k.reward_score ?? 0;
  description.value = k.description ?? '';
  caption.value = k.caption ?? '';
  url.value = k.url ?? '';
  image.value = k.image ?? '';
}
watch(() => props.activity, syncFromProp, { immediate: true, deep: true });

async function patch(patchBody: any) {
  saving.value = true;
  try {
    const res = await fetch(`/api/activity/${encodeURIComponent(props.activity.id)}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(patchBody),
    });
    if (!res.ok) { toasts.push('err', `update activity: ${res.status}`); return; }
    if (chat.manifest) {
      const target = chat.manifest.activities.find((a: any) => a.id === props.activity.id);
      if (target) Object.assign(target, patchBody);
    }
  } finally {
    saving.value = false;
  }
}

function commitTitle() {
  if (title.value !== (props.activity.title ?? '')) patch({ title: title.value });
}

function commitLearnBody() {
  if (body.value !== (props.activity.kind?.body ?? '')) {
    patch({ kind: { type: 'learn', body: body.value } });
  }
}

function commitAsk() {
  patch({
    kind: {
      type: 'ask',
      question: question.value,
      options: [...options.value],
      correct: correct.value,
      explanation: explanation.value,
      reward_score: Number(rewardScore.value),
    }
  });
}

function commitDo() {
  const k = props.activity.kind;
  patch({
    kind: {
      type: 'do',
      description: description.value,
      target_level: k.target_level,
      target: k.target,
      reward_score: Number(rewardScore.value),
    }
  });
}

function commitSee() {
  const mode = seeMode.value;
  if (mode === 'url') {
    const tips = props.activity.kind?.tooltips || [];
    patch({ kind: { type: 'see', mode: 'url', url: url.value, caption: caption.value, tooltips: tips } });
  } else if (mode === 'image') {
    patch({ kind: { type: 'see', mode: 'image', image: image.value, caption: caption.value } });
  }
}
</script>

<template>
  <div class="activity-card">
    <div class="activity-head" @click="expanded = !expanded">
      <span class="type-badge">{{ kind }}</span>
      <span class="activity-title">{{ activity.title || activity.id }}</span>
      <RefinePopover label="this activity" :subject="`activity '${activity.id}' (${activity.title})`" />
    </div>
    <template v-if="expanded">
      <div class="activity-fields">
        <div>
          <label>Title</label>
          <input v-model="title" @blur="commitTitle" @keydown.enter="commitTitle" placeholder="Activity title" />
        </div>

        <!-- Learn -->
        <template v-if="kind === 'learn'">
          <div>
            <label>Content (markdown)</label>
            <ExpandableTextarea
              v-model="body"
              @commit="commitLearnBody"
              placeholder="Educational content..."
              :rows="6"
              label="Learn Activity Content"
              mono
            />
          </div>
        </template>

        <!-- Ask -->
        <template v-if="kind === 'ask'">
          <div>
            <label>Question</label>
            <input v-model="question" @blur="commitAsk" placeholder="Quiz question" />
          </div>
          <div>
            <label>Options (select correct answer)</label>
            <div class="options-list">
              <div class="option-row" v-for="(opt, i) in options" :key="i">
                <input type="radio" :name="`correct-${activity.id}`" :checked="correct === i" @change="correct = i; commitAsk()" />
                <input type="text" v-model="options[i]" @blur="commitAsk" />
              </div>
            </div>
          </div>
          <div>
            <label>Explanation</label>
            <ExpandableTextarea
              v-model="explanation"
              @commit="commitAsk"
              placeholder="Shown after answering"
              :rows="3"
              label="Explanation"
            />
          </div>
          <div>
            <label>Reward score</label>
            <input type="number" v-model.number="rewardScore" @blur="commitAsk" />
          </div>
        </template>

        <!-- Do -->
        <template v-if="kind === 'do'">
          <div>
            <label>Description</label>
            <ExpandableTextarea
              v-model="description"
              @commit="commitDo"
              placeholder="Quest description"
              :rows="3"
              label="Quest Description"
            />
          </div>
          <div>
            <label>Reward score</label>
            <input type="number" v-model.number="rewardScore" @blur="commitDo" />
          </div>
        </template>

        <!-- See -->
        <template v-if="kind === 'see'">
          <div v-if="seeMode === 'url'">
            <label>URL</label>
            <input v-model="url" @blur="commitSee" placeholder="https://..." />
            <label>Tooltips</label>
            <TooltipEditor
              :tooltips="activity.kind?.tooltips || []"
              :url="url"
              @update="(tips: any[]) => { if (!activity.kind.tooltips) activity.kind.tooltips = []; activity.kind.tooltips = tips; commitSee(); }"
            />
          </div>
          <div v-if="seeMode === 'image'">
            <label>Image (asset key)</label>
            <input v-model="image" @blur="commitSee" placeholder="sprite_key" />
          </div>
          <div>
            <label>Caption</label>
            <input v-model="caption" @blur="commitSee" placeholder="Image/URL caption" />
          </div>
        </template>
      </div>
      <div v-if="saving" class="saving">saving...</div>
    </template>
  </div>
</template>
