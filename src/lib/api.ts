import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type ProjectStatus = 'attention' | 'active' | 'stalled';

/** Matches MAX_TODOS in src-tauri/src/core/static_info.rs. */
export const MAX_PROJECT_TODOS = 300;

export const INTERVAL_ERROR = '请输入 10 到 86400 之间的整数秒，或设为 0 关闭定时刷新。';
export const INTERVAL_WARNING = '刷新间隔超出范围，已临时调整。请在「根目录与忽略」中检查并保存。';

export function validRefreshInterval(seconds: number): boolean {
  return seconds === 0 || (Number.isInteger(seconds) && seconds >= 10 && seconds <= 86400);
}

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

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  checked_at: number;
}

/** Only app-authored messages are suitable for toasts and inline errors. */
export class ApiError extends Error {
  readonly command: string;

  constructor(command: string, message: string) {
    super(message);
    this.name = 'ApiError';
    this.command = command;
  }
}

export function errorMessage(error: unknown, fallback = '操作未完成，请重试。'): string {
  return error instanceof ApiError ? error.message : fallback;
}

// Native errors may contain local paths, database details or a model's response body.
// Match known conditions, but never interpolate the rejected value into the UI.
function describeError(command: string, error: unknown): string {
  const detail = typeof error === 'string' ? error : error instanceof Error ? error.message : '';
  if (detail.startsWith('无法读取配置')) return '无法读取配置，请检查数据目录中配置文件的格式和读取权限后重试。';
  if (detail.startsWith('无法读取规则')) return '无法读取规则，请检查数据目录中规则文件的格式和读取权限后重试。';
  if (detail.startsWith('配置已变化')) return '配置已变化，请返回总览刷新后重试。';
  switch (command) {
    case 'get_dashboard': return '无法读取本地数据，请检查数据目录的访问权限后重新加载。';
    case 'scan_projects_cmd': return detail.startsWith('扫描正在进行中')
      ? '扫描正在进行中，请稍后再试。' : '本次刷新未完成，请检查项目目录和可用磁盘空间。';
    case 'update_rules': return '规则未能保存，请检查数据目录是否可写。';
    case 'update_config':
      if (detail.startsWith('刷新间隔')) return INTERVAL_ERROR;
      return '设置未能保存，请检查数据目录是否可写。';
    case 'update_ai_config': return '设置未能保存，请检查数据目录是否可写。';
    case 'pick_project_folder': return '无法选择文件夹，请尝试手动输入路径。';
    case 'reveal_in_explorer': return '无法打开目录，请检查目录是否存在且可以访问。';
    case 'get_recent_commits': return '无法读取提交记录，请检查项目目录后重试。';
    case 'get_project_todos': return detail.startsWith('项目快照已变化')
      ? '项目内容已变化，请返回总览刷新后重试。' : '其余待办暂时无法读取，请重试。';
    case 'open_todo': return '无法打开待办位置，请确认文件仍在项目中，或刷新后重试。';
    case 'save_note':
      if (detail.startsWith('备注内容不能超过')) return '备注最多可写 20000 个字符，请精简后保存。';
      return '备注未保存，请检查数据目录是否可写后重试。';
    case 'check_update':
      if (detail.startsWith('暂无已发布的版本')) return '暂无已发布的版本。';
      if (detail.startsWith('检查更新过于频繁')) return '检查更新过于频繁，请稍后重试。';
      return '暂时无法连接更新服务，请检查网络或稍后重试。';
    case 'get_ai_status': return '无法读取本地 AI 状态，请刷新后重试。';
    case 'stop_ai_model': return '未能停止模型，请刷新状态后重试。';
    case 'start_ai_model':
    case 'ai_analyze_project':
      if (detail.startsWith('按需推理已关闭')) return '请先在「本地 AI」中启用并保存。';
      if (detail.startsWith('未找到项目')) return '请返回总览刷新项目后重试。';
      if (detail.startsWith('未找到 llama')) return '请在本地 AI 设置中指定 llama.cpp 程序的位置。';
      if (detail.startsWith('未在 ')) return '未找到对话模型，请检查模型目录并重新选择模型。';
      if (detail.startsWith('模型正在')) return '模型正在忙，请稍后重试。';
      if (detail.startsWith('端口 ')) return '本地 AI 服务尚未就绪，请稍后重试或在高级设置中更换端口。';
      if (detail.startsWith('本地模型服务启动超时')) return '启动模型用时过长，请尝试选择较小的模型。';
      if (detail.startsWith('本地模型的输出意外中断')) return '模型输出意外中断，请重新生成。';
      if (detail.startsWith('本地模型返回了空内容')) return '模型没有返回摘要，请重新生成。';
      if (command === 'start_ai_model' || detail.startsWith('本地模型服务启动') || detail.startsWith('启动本地模型'))
        return '模型未能启动，请检查程序路径和所选模型。';
      return '暂时无法生成摘要，请重试或检查本地 AI 设置。';
    default: return '操作未完成，请稍后重试。';
  }
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new ApiError(command, describeError(command, error));
  }
}

function dashboardMessages(data: DashboardData): DashboardData {
  const warnings = new Set<string>();
  for (const warning of data.warnings) {
    if (warning.startsWith('无法访问项目根目录，已跳过：')) {
      const root = warning.slice('无法访问项目根目录，已跳过：'.length);
      const index = data.config.roots.indexOf(root);
      const label = index < 0 ? '部分目录' : `第 ${index + 1} 个根目录`;
      warnings.add(`${label}无法访问，已跳过。请在「根目录与忽略」中检查路径和访问权限。`);
    } else if (warning.startsWith('数据保存在 C 盘')) {
      warnings.add('数据保存在 C 盘。如需迁移，请退出应用，复制数据目录并设置 PULSEBOARD_CACHE。');
    } else if (warning.startsWith('刷新间隔')) {
      warnings.add(INTERVAL_WARNING);
    } else if (warning.startsWith('部分目录无法读取')) {
      warnings.add('部分目录无法读取，扫描结果可能不完整。请检查访问权限后刷新。');
    } else if (warning.startsWith('部分项目快照损坏')) {
      warnings.add('部分项目快照损坏，请刷新以重新扫描并生成快照。');
    } else if (warning.startsWith('无法读取规则') || warning.startsWith('无法读取配置')) {
      warnings.add(describeError('get_dashboard', warning));
    } else {
      warnings.add('部分扫描信息未能保存，请检查数据目录是否可写以及磁盘空间是否充足。');
    }
  }
  return { ...data, warnings: [...warnings] };
}

export function getDashboard(): Promise<DashboardData> {
  return call<DashboardData>('get_dashboard').then(dashboardMessages);
}

export function scanProjects(full: boolean): Promise<DashboardData> {
  return call<DashboardData>('scan_projects_cmd', { full }).then(dashboardMessages);
}

export function updateConfig(config: AppConfig, baseline?: AppConfig): Promise<AppConfig> {
  const previous = baseline && {
    roots: baseline.roots,
    ignore: baseline.ignore,
    refresh_interval_sec: baseline.refresh_interval_sec,
  };
  return call<AppConfig>('update_config', { config, previous });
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

export function checkUpdate(force = false): Promise<UpdateInfo> {
  return call<UpdateInfo>('check_update', { force });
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
