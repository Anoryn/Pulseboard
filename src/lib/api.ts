import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type ProjectStatus = 'attention' | 'active' | 'stalled';

export interface TodoItem {
  file: string;
  line: number;
  kind: string;
  content: string;
}

export interface CommitItem {
  hash: string;
  full_hash: string;
  message: string;
  author: string;
  time: number;
}

export interface GitInfo {
  is_repo: boolean;
  branch: string | null;
  dirty_files: number;
  stash_count: number;
  last_commit_time: number | null;
  last_commit_message: string | null;
  ahead: number;
  behind: number;
  commits_30d: number;
  head_hash: string | null;
}

export interface StructureInfo {
  languages: string[];
  tech_stack: string[];
  has_readme: boolean;
  has_tests: boolean;
  dependencies: string[];
  file_count: number;
}

export interface ProjectInfo {
  id: string;
  name: string;
  path: string;
  markers: string[];
  git: GitInfo;
  /** Preview of the first 30 entries. todo_count includes remaining entries. */
  todos: TodoItem[];
  todo_count: number;
  structure: StructureInfo;
  last_modified: number | null;
  fingerprint: string;
  cached: boolean;
  scanned_at: number;
  error: string | null;
}

export interface ProjectAssessment {
  status: ProjectStatus;
  status_label: string;
  score: number;
  reasons: string[];
}

export interface DashboardProject {
  project: ProjectInfo;
  assessment: ProjectAssessment;
}

export interface RuleConfig {
  stale_days: number;
  attention_stale_days: number;
  todo_threshold: number;
  check_readme: boolean;
  check_tests: boolean;
}

export interface IgnoreConfig {
  paths: string[];
  names: string[];
}

export interface AppConfig {
  roots: string[];
  ignore: IgnoreConfig;
  refresh_interval_sec: number;
  rules: RuleConfig;
  notes: Record<string, string>;
  ai: AiConfig;
}

export interface DashboardData {
  projects: DashboardProject[];
  config: AppConfig;
  rules: RuleConfig;
  cache_dir: string;
  warnings: string[];
  last_scan_at: number | null;
  scan_duration_ms: number;
  incremental: boolean;
}

export interface ScanProgress {
  phase: string;
  current: number;
  total: number;
  message: string;
}

export interface AiConfig {
  enabled: boolean;
  llama_exe: string | null;
  models_dir: string;
  model: string | null;
  port: number;
  context_size: number;
  n_gpu_layers: number;
}

export interface AiModelInfo {
  name: string;
  path: string;
  size_bytes: number;
  is_mmproj: boolean;
}

export interface AiStatus {
  llama_exe: string | null;
  models_dir: string;
  models: AiModelInfo[];
  selected_model: string | null;
  port: number;
  running: boolean;
  managed: boolean;
  ready: boolean;
}

export interface AiAnalysis {
  project_id: string;
  model: string;
  summary: string;
  created_at: number;
}

/** 统一封装后端调用错误，便于界面展示可读的中文提示。 */
export class ApiError extends Error {
  readonly command: string;

  constructor(command: string, message: string) {
    super(message);
    this.name = 'ApiError';
    this.command = command;
  }
}

function describeError(error: unknown): string {
  if (error instanceof Error && error.message.trim()) {
    return error.message;
  }
  if (typeof error === 'string' && error.trim()) {
    return error;
  }
  if (typeof error === 'object' && error !== null && 'message' in error) {
    const message = (error as { message?: unknown }).message;
    if (typeof message === 'string' && message.trim()) {
      return message;
    }
  }
  return '后端命令执行失败，请稍后重试';
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new ApiError(command, describeError(error));
  }
}

export function getDashboard(): Promise<DashboardData> {
  return call<DashboardData>('get_dashboard');
}

export function scanProjects(full: boolean): Promise<DashboardData> {
  return call<DashboardData>('scan_projects_cmd', { full });
}

export function updateConfig(config: AppConfig): Promise<AppConfig> {
  return call<AppConfig>('update_config', { config });
}

export function updateRules(rules: RuleConfig): Promise<RuleConfig> {
  return call<RuleConfig>('update_rules', { rules });
}

export function pickProjectFolder(): Promise<string | null> {
  return call<string | null>('pick_project_folder');
}

export function revealInExplorer(path: string): Promise<void> {
  return call<void>('reveal_in_explorer', { path });
}

export function getRecentCommits(path: string, limit?: number): Promise<CommitItem[]> {
  return call<CommitItem[]>('get_recent_commits', limit === undefined ? { path } : { path, limit });
}

export function getProjectTodos(projectId: string, fingerprint: string): Promise<TodoItem[]> {
  return call<TodoItem[]>('get_project_todos', { projectId, fingerprint });
}

export function saveNote(projectId: string, content: string): Promise<void> {
  return call<void>('save_note', { projectId, content });
}

export function openTodo(projectPath: string, file: string, line: number): Promise<void> {
  return call<void>('open_todo', { projectPath, file, line });
}

export function onScanProgress(handler: (payload: ScanProgress) => void): Promise<UnlistenFn> {
  return listen<ScanProgress>('scan-progress', (event) => handler(event.payload));
}

export function getAiStatus(): Promise<AiStatus> {
  return call<AiStatus>('get_ai_status');
}

export function startAiModel(): Promise<AiStatus> {
  return call<AiStatus>('start_ai_model');
}

export function stopAiModel(): Promise<AiStatus> {
  return call<AiStatus>('stop_ai_model');
}

export function updateAiConfig(ai: AiConfig): Promise<AiConfig> {
  return call<AiConfig>('update_ai_config', { ai });
}

export function aiAnalyzeProject(projectId: string, receive: (text: string) => void) {
  const onDelta = new Channel<string>(receive);
  return {
    result: call<AiAnalysis>('ai_analyze_project', { projectId, onDelta }),
    cancel: async () => {
      // A very fast close can race registration of the async Tauri command.
      const cancel = () => call<boolean>('cancel_ai_analysis', { requestId: onDelta.id });
      if (await cancel()) return;
      await new Promise((resolve) => window.setTimeout(resolve, 100));
      if (!await cancel()) throw new Error('分析请求已结束或尚未开始');
    },
  };
}
