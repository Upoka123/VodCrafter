export type Us = number;
export type Ease = "linear" | "hold" | "in" | "out" | "in_out" | "back";
export interface Keyframe {
  t: Us;
  v: number;
  e?: Ease;
}
export type Value = number | boolean | string | { k: Keyframe[] };
export type AnimKind = "fade" | "pop" | "slide_up" | "slide_down" | "slide_left" | "slide_right" | "zoom" | "spin";
export type Blend = "normal" | "add" | "multiply" | "screen" | "overlay" | "darken" | "lighten" | "difference" | "soft_light";
export type Fit = "contain" | "cover" | "stretch";
export type Reveal = "none" | "highlight" | "fill" | "words" | "typewriter";
export type Shape = "rect" | "ellipse" | "triangle" | "arrow" | "star" | "ring";

export interface TextStyle {
  font: string;
  size: number;
  weight: number;
  italic: boolean;
  color: string;
  stroke_color: string;
  stroke_width: number;
  shadow_color: string;
  shadow_x: number;
  shadow_y: number;
  shadow_blur: number;
  bg_color: string;
  bg_pad: number;
  bg_radius: number;
  align: "left" | "center" | "right";
  line_height: number;
  letter_spacing: number;
  max_width: number;
  uppercase: boolean;
  reveal: Reveal;
  highlight_color: string;
}
export interface Word {
  t: Us;
  d: Us;
  text: string;
}
export type Source =
  | { type: "media"; media: string; in: Us; audio_stream?: number }
  | { type: "text"; text: string; style: TextStyle; words?: Word[] }
  | { type: "shape"; shape: Shape; w: number; h: number; fill: string; stroke_color?: string; stroke_width?: number; radius?: number }
  | { type: "solid"; color: string };
export interface Effect {
  id: string;
  kind: string;
  enabled?: boolean;
  params?: Record<string, Value>;
}
export interface Transition {
  kind: string;
  duration: Us;
  params?: Record<string, Value>;
}
export interface Anim {
  kind: AnimKind;
  duration: Us;
}
export interface Clip {
  id: string;
  name: string;
  start: Us;
  duration: Us;
  source: Source;
  props?: Record<string, Value>;
  fit?: Fit;
  blend?: Blend;
  effects?: Effect[];
  transition_in?: Transition | null;
  transition_out?: Transition | null;
  anim_in?: Anim | null;
  anim_out?: Anim | null;
  disabled?: boolean;
  muted?: boolean;
  fade_in?: Us;
  fade_out?: Us;
  denoise?: boolean;
  voice_enhance?: boolean;
  note?: string | null;
}
export type TrackKind = "video" | "text" | "audio";
export interface Track {
  id: string;
  kind: TrackKind;
  name: string;
  hidden?: boolean;
  locked?: boolean;
  muted?: boolean;
  solo?: boolean;
  volume?: number;
  duck_db?: number;
  clips: Clip[];
}
export interface Marker {
  id: string;
  t: Us;
  label: string;
  color?: string;
}
export interface Timeline {
  width: number;
  height: number;
  fps_num: number;
  fps_den: number;
  background: string;
  tracks: Track[];
  markers: Marker[];
}
export type Op = { op: string } & Record<string, unknown>;

export interface Project {
  id: string;
  name: string;
  media_id: string | null;
  concept_id: string | null;
  revision: number;
  can_undo: boolean;
  can_redo: boolean;
  last_export: string | null;
  updated_at: number;
  timeline: Timeline;
}
export interface ProjectSummary {
  id: string;
  name: string;
  media_id: string | null;
  duration: Us;
  clips: number;
  width: number;
  height: number;
  poster: [string, Us] | null;
  last_export: string | null;
  updated_at: number;
}
export interface Edit {
  revision: number;
  created: string[];
  can_undo: boolean;
  can_redo: boolean;
  label: string;
  timeline: Timeline;
}
export interface HistoryEntry {
  seq: number;
  label: string;
  author: string;
  at: number;
  current: boolean;
}
export type Role = "vod" | "reference" | "asset" | "cover";
export interface Media {
  id: string;
  path: string;
  name: string;
  kind: "video" | "audio" | "image";
  role: Role;
  folder_id?: string | null;
  probe: { video: { width: number; height: number; fps: number; codec: string } | null; audio: { codec: string; channels: number }[] };
  duration: Us;
  size: number;
  origin: string | null;
  proxy: string | null;
  summary: string | null;
  created_at: number;
  online: boolean;
  playable: boolean;
}
export interface AnalysisStatus {
  state: "none" | "partial" | "done";
  signals: number;
  utterances: number;
  events: number;
  stories: number;
  language: string | null;
  warnings: string[];
}
export interface StreamEvent {
  id: string;
  start: Us;
  end: Us;
  category: string;
  title: string;
  description: string;
  importance: number;
  confidence: number;
  emotion: string | null;
  entities: string[];
  source: string;
}
export interface Story {
  id: string;
  title: string;
  summary: string;
  score: number;
  events: [string, string][];
}
export interface Analysis {
  status: AnalysisStatus;
  events: StreamEvent[];
  links: { src: string; dst: string; kind: string; reason: string }[];
  stories: Story[];
  speakers: { idx: number; name: string | null; seconds: number }[];
}
export interface Utterance {
  id: number;
  start: Us;
  end: Us;
  text: string;
  speaker: number | null;
}
export interface Hit {
  media: string;
  kind: "speech" | "event" | "topic" | "picture" | "screen_text";
  start: Us;
  end: Us;
  text: string;
  score: number;
}
export interface Beat {
  role: string;
  title: string;
  purpose: string;
  link?: string;
  start: Us;
  end: Us;
  events: string[];
}
export interface Concept {
  id: string;
  media_id: string;
  title: string;
  score: number;
  status: "proposed" | "generated" | "rejected";
  project_id: string | null;
  created_at: number;
  source_duration: Us;
  alternatives: string[];
  hook: string;
  synopsis: string;
  ending: string;
  why: string;
  thumbnail: string;
  target: Us;
  cold_open: [Us, Us] | null;
  beats: Beat[];
  overlaps: [string, number][];
  /** An upright clip instead of a long video; `hook` is then the text on the picture. */
  short: boolean;
  caption: string;
  tags: string[];
  /** 1 good, -1 bad, 0 not rated. */
  rating: number;
  note: string;
}
export interface Style {
  description: string;
  guidance: string;
  max_pause: number;
  min_skip: number;
  punch_ratio: number;
  punch_scale: number;
  slow_zooms_per_minute: number;
  slow_zoom_scale: number;
  transition: string;
  transition_seconds: number;
  cold_open: boolean;
  section_titles: boolean;
  captions: boolean;
  caption_words: number;
  caption_y: number;
  caption_style: TextStyle;
  saturation: number;
  contrast: number;
  music: boolean;
  music_db: number;
  duck_db: number;
  effects_per_minute: number;
  voice_enhance: boolean;
  closeness: number;
  measured: Record<string, unknown> | null;
}
export interface StyleProfile {
  id: string;
  name: string;
  style: Style;
  sources: string[];
  builtin: boolean;
}
export interface Job {
  id: string;
  kind: string;
  title: string;
  payload: Record<string, unknown>;
  status: "queued" | "running" | "done" | "failed" | "cancelled";
  progress: number;
  message: string;
  result: Record<string, unknown> | null;
  error: string | null;
  media_id: string | null;
  project_id: string | null;
  created_at: number;
  started_at: number | null;
  finished_at: number | null;
}
export interface Issue {
  level: "error" | "warning" | "info";
  code: string;
  message: string;
  t?: Us;
  end?: Us;
  clip?: string;
}
export interface Export {
  id: string;
  project_id: string | null;
  name: string;
  path: string;
  settings: ExportSettings;
  report: { passed: boolean; issues: Issue[]; loudness: number | null; true_peak: number | null; fixes: string[] } | null;
  created_at: number;
  exists: boolean;
  size: number;
}
export interface ExportSettings {
  name: string;
  codec: "h264" | "hevc";
  height: number;
  fps: number;
  quality: "draft" | "high" | "master";
  bitrate_kbps: number;
  audio_kbps: number;
  encoder: "auto" | "nvenc" | "cpu";
  loudness: number | null;
  start: Us | null;
  end: Us | null;
}
export interface ParamSpec {
  id: string;
  name: string;
  type: "number" | "color" | "bool" | "choice";
  default: Value;
  min: number;
  max: number;
  step: number;
  unit: string;
  options: string[];
  slot: number;
}
export interface EffectSpec {
  id: string;
  name: string;
  category: string;
  type: "effect" | "transition";
  passes: number;
  hint: string;
  params: ParamSpec[];
  wgsl: string;
  custom: boolean;
}
export interface Settings {
  theme: "dark" | "light";
  llm_provider: "auto" | "anthropic" | "claude_code" | "openai" | "none";
  anthropic_api_key: string;
  llm_model: string;
  llm_scan_model: string;
  llm_effort: string;
  openai_base_url: string;
  openai_api_key: string;
  openai_model: string;
  whisper_model: string;
  language: string;
  speaker_detection: boolean;
  visual_analysis: boolean;
  ocr: boolean;
  vision_review: boolean;
  encoder: string;
  ffmpeg_dir: string;
  export_dir: string;
  music_dir: string;
  youtube_client_id: string;
  youtube_client_secret: string;
  auto_update: boolean;
}
export interface SystemInfo {
  version: string;
  data_dir: string;
  export_dir: string;
  free_bytes: number | null;
  ffmpeg: string | null;
  ffmpeg_error: string | null;
  nvenc: boolean;
  ai_installed: boolean;
  llm: "anthropic" | "claude_code" | "openai" | null;
  claude_code: boolean;
  mcp: { command: string; args: string[] } | null;
}
export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  text: string;
  steps: { tool: string; detail: string; status: "running" | "done" | "failed" }[];
  error: string | null;
}

export interface Look {
  font: string;
  color: string;
  stroke_color: string;
  box_color: string;
  uppercase: boolean;
  cutout: boolean;
}
export interface Sample {
  url: string;
  title: string;
  description: string;
  cover: string;
  auto: boolean;
}
export interface Folder {
  id: string;
  name: string;
  about: string;
  style: string;
  title_guide: string;
  description_guide: string;
  footer: string;
  cover_guide: string;
  look: Look;
  channel: string;
  titles: string[];
  covers: string[];
  samples: Sample[];
  moment_guide: string;
  layout: "" | "auto" | "fill" | "fit";
  rules: string;
  own: string[];
  learned: string[];
  media: string[];
}
export interface Chapter {
  /** Seconds. */
  t: number;
  title: string;
}
export interface Cover {
  id: string;
  media: string;
  t: Us;
  text: string;
  side: "left" | "right" | "center";
  background: "scene" | "blur" | "dark" | "color";
  tint: string;
  zoom: number;
  text_size: number;
  text_x: number;
  text_y: number;
  person_size: number;
  person_x: number;
  person_y: number;
  look: Look;
  file: string;
}
export interface Package {
  titles: string[];
  title: string;
  body: string;
  footer: string;
  chapters: Chapter[];
  tags: string[];
  covers: Cover[];
  cover: string;
  description: string;
  stale: boolean;
  duration: number;
}
export type When = "now" | "slots" | "next_day";
export type Privacy = "public" | "unlisted" | "private";
export interface Schedule {
  when: When;
  times: string[];
  days: number[];
  privacy: Privacy;
  review: boolean;
  category: string;
  made_for_kids: boolean;
  notify: boolean;
}
export interface Account {
  id: string;
  name: string;
  channel: string;
  handle: string;
  avatar: string;
  schedule: Schedule;
}
export interface Plan {
  account: string;
  review: boolean;
  when: When | "";
  privacy: Privacy | "";
  publish_at: number | null;
}
export interface Publication {
  id: string;
  project_id: string;
  account_id: string;
  status: "review" | "queued" | "uploading" | "uploaded" | "failed";
  privacy: Privacy;
  publish_at: number | null;
  video_id: string | null;
  error: string | null;
  created_at: number;
}
export interface YouTube {
  accounts: Account[];
  publications: Publication[];
  ready: boolean;
}
export interface Watch {
  id: string;
  channel: string;
  source: "both" | "twitch" | "vodvod";
  enabled: boolean;
  min_minutes: number;
  count: number;
  clips: number;
  minutes: number;
  brief: string;
  style: string;
  publish: Plan | null;
  checked_at: number | null;
  error: string | null;
  items: { key: string; title: string; url: string; duration: number; started_at: number | null; status: "waiting" | "skipped" | "started"; job_id: string | null }[];
}
