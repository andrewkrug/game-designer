// Event envelope streamed from the Rust backend over WebSocket.
// Mirrors crates/designer/src/agent.rs::AgentEvent serde shape.
export type AgentEvent =
  | { type: 'turn_start' }
  | { type: 'assistant_text'; text: string }
  | { type: 'thinking'; text: string }
  | { type: 'tool_use_start'; id: string; name: string; input: any }
  | { type: 'tool_use_result'; id: string; content: string; is_error: boolean }
  | { type: 'manifest_update'; manifest: GameManifest }
  | { type: 'error'; message: string }
  | { type: 'turn_end'; finalized: boolean };

export type ServerMsg =
  | { type: 'connected' }
  | { type: 'build_ok'; out: string }
  | { type: 'build_err'; message: string }
  | { type: 'event'; }  // placeholder; actual event is inlined
  | ({ type: 'event' } & AgentEvent);

export interface Entity {
  id: string; sprite: string; width: number; height: number;
  behavior: any; hp?: number; damage?: number;
}
export interface LoadScreen {
  image?: string | null;
  caption?: string;
  timing?: { mode: 'realtime'; min_seconds?: number } | { mode: 'fixed'; duration_seconds: number };
}
export interface Level {
  id: string; title?: string; width: number; height: number;
  tiles: string[]; spawns: Array<{entity: string; x: number; y: number}>;
  player_start: [number, number]; exit: [number, number];
  load_screen?: LoadScreen;
  background_image?: string | null;
  background_color?: string | null;
  music?: string | null;
}
export interface Mission {
  id: string; title: string; description: string; levels: Level[];
}
export interface SoundEffects {
  mission_complete?: string | null;
  level_complete?: string | null;
  game_over?: string | null;
  player_hurt?: string | null;
  pickup?: string | null;
  jump?: string | null;
  enemy_defeat?: string | null;
  activity_correct?: string | null;
  activity_wrong?: string | null;
  ui_confirm?: string | null;
}
export interface Tooltip {
  text: string;
  x: number; y: number;
  width: number; height: number;
  orientation: 'horizontal' | 'vertical';
}
export interface MapNode {
  label: string;
  x: number; y: number;
  icon?: string | null;
  initially_unlocked?: boolean;
  /** When true (default), must be completed to unlock connected nodes.
   *  When false, connected nodes unlock as soon as this node is reachable. */
  blocking?: boolean;
  level_id?: string;
  activity_id?: string;
}
export interface WorldMap {
  background_image?: string | null;
  background_color: string;
  music?: string | null;
  nodes: MapNode[];
  paths: [number, number][];
  start_node: number;
}
export interface GameManifest {
  name: string; version: string;
  title: string; description: string;
  world: { gravity: number; scroll_speed: number; tile_size: number; music: string; background_color: string; background_image?: string | null };
  player: Entity;
  enemies: Entity[];
  collectibles: Entity[];
  mission: Mission;
  activities: any[];
  assets: { sprites: Record<string, string>; audio: Record<string, string> };
  sfx?: SoundEffects;
  world_map?: WorldMap | null;
}

// In-UI representation of a chat message.
export type ChatMsg =
  | { kind: 'user'; text: string }
  | { kind: 'assistant'; blocks: AssistantBlock[] };

export type AssistantBlock =
  | { kind: 'text'; text: string }
  | { kind: 'thinking'; text: string }
  | { kind: 'tool'; id: string; name: string; input: any;
      status: 'running' | 'done' | 'err'; resultSummary?: string; artifact?: string };
