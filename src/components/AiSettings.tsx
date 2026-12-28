import { useCallback, useEffect, useState } from 'react';
import {
  getAiStatus,
  getDashboard,
  startAiModel,
  stopAiModel,
  type AiConfig,
  type AiStatus,
  type AppConfig,
} from '../lib/api';
import {
  IconAlert,
  IconCheck,
  IconCpu,
  IconPlay,
  IconRefresh,
  IconStop,
} from '../lib/icons';

interface AiSettingsProps {
  onSaveAiConfig: (ai: AiConfig) => Promise<AiConfig>;
  onToast: (message: string, kind?: 'success' | 'error') => void;
}

interface AiDraft {
  enabled: boolean;
  llama_exe: string;
  models_dir: string;
  model: string;
  port: string;
  context_size: string;
  n_gpu_layers: string;
}

type BusyAction = 'refresh' | 'save' | 'start' | 'stop' | null;

const DEFAULT_MODELS_DIR = 'E:\\AIModels';

function errorMessage(err: unknown, fallback: string): string {
  return err instanceof Error && err.message.trim() ? err.message : fallback;
}

function formatModelSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '未知大小';
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(bytes / 1024 ** 2))} MB`;
}

function runtimeStatus(status: AiStatus): { text: string; tone: 'ok' | 'warn' | 'muted' } {
  if (status.running && status.managed && status.ready) {
    return { text: '由 Pulseboard 托管，就绪', tone: 'ok' };
  }
  if (status.running && status.managed) {
    return { text: '由 Pulseboard 托管，启动中', tone: 'warn' };
  }
  if (status.running || (status.ready && !status.managed)) {
    return { text: '外部服务复用', tone: 'ok' };
  }
  return { text: '未启动', tone: 'muted' };
}

function toDraft(status: AiStatus, base: AiConfig | null): AiDraft {
  // 表单绑定已保存的配置值；状态中的自动探测结果只作为展示与兜底，避免保存时误固化
  return {
    enabled: base?.enabled ?? false,
    llama_exe: base ? (base.llama_exe ?? '') : (status.llama_exe ?? ''),
    models_dir: base?.models_dir || status.models_dir || DEFAULT_MODELS_DIR,
    model: base ? (base.model ?? '') : (status.selected_model ?? ''),
    port: String(base?.port ?? status.port ?? 9940),
    context_size: String(base?.context_size ?? 4096),
    n_gpu_layers: String(base?.n_gpu_layers ?? 99),
  };
}

function toConfig(draft: AiDraft): AiConfig {
  return {
    enabled: draft.enabled,
    llama_exe: draft.llama_exe.trim() || null,
    models_dir: draft.models_dir.trim() || DEFAULT_MODELS_DIR,
    model: draft.model || null,
    port: Number(draft.port.trim()),
    context_size: Number(draft.context_size.trim()),
    n_gpu_layers: Number(draft.n_gpu_layers.trim()),
  };
}

function validate(config: AiConfig): string | null {
  if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) {
    return '服务端口需为 1 ~ 65535 之间的整数';
  }
  if (!Number.isInteger(config.context_size) || config.context_size < 512 || config.context_size > 262144) {
    return '上下文长度需为 512 ~ 262144 之间的整数';
  }
  if (!Number.isInteger(config.n_gpu_layers) || config.n_gpu_layers < 0 || config.n_gpu_layers > 999) {
    return 'GPU 卸载层数需为 0 ~ 999 之间的整数';
  }
  return null;
}

export function AiSettings({ onSaveAiConfig, onToast }: AiSettingsProps) {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [configBase, setConfigBase] = useState<AiConfig | null>(null);
  const [draft, setDraft] = useState<AiDraft | null>(null);
  const [dirty, setDirty] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<BusyAction>(null);
  const [error, setError] = useState<string | null>(null);

  const loadStatus = useCallback(async (syncDraft: boolean) => {
    const [nextStatus, snapshot] = await Promise.all([getAiStatus(), getDashboard()]);
    const savedAi = (snapshot.config as AppConfig & { ai?: AiConfig }).ai ?? null;
    setStatus(nextStatus);
    setConfigBase(savedAi);
    if (syncDraft) setDraft(toDraft(nextStatus, savedAi));
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    void loadStatus(true)
      .catch((err) => {
        if (!cancelled) setError(errorMessage(err, '无法读取本地 AI 状态'));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [loadStatus]);

  const updateField = <K extends keyof AiDraft>(key: K, value: AiDraft[K]) => {
    setDraft((prev) => (prev ? { ...prev, [key]: value } : prev));
    setDirty(true);
  };

  const refresh = async () => {
    setBusy('refresh');
    setError(null);
    try {
      await loadStatus(!dirty);
      onToast('本地 AI 状态已刷新', 'success');
    } catch (err) {
      setError(errorMessage(err, '刷新状态失败'));
    } finally {
      setBusy(null);
    }
  };

  const save = async () => {
    if (!draft) return;
    const config = toConfig(draft);
    const invalid = validate(config);
    if (invalid) {
      setError(invalid);
      return;
    }
    setBusy('save');
    setError(null);
    try {
      const saved = await onSaveAiConfig(config);
      setConfigBase(saved);
      setDraft({
        enabled: saved.enabled,
        llama_exe: saved.llama_exe ?? '',
        models_dir: saved.models_dir || DEFAULT_MODELS_DIR,
        model: saved.model ?? '',
        port: String(saved.port),
        context_size: String(saved.context_size),
        n_gpu_layers: String(saved.n_gpu_layers),
      });
      setDirty(false);
      setStatus(await getAiStatus());
      onToast('本地 AI 配置已保存', 'success');
    } catch (err) {
      const text = errorMessage(err, '保存配置失败');
      setError(text);
      onToast(text, 'error');
    } finally {
      setBusy(null);
    }
  };

  const start = async () => {
    setBusy('start');
    setError(null);
    try {
      const next = await startAiModel();
      setStatus(next);
      if (!dirty) setDraft(toDraft(next, configBase));
      onToast(next.ready ? '本地模型已就绪' : '本地模型启动中，请稍后刷新状态', 'success');
    } catch (err) {
      const text = errorMessage(err, '启动模型失败');
      setError(text);
      onToast(text, 'error');
    } finally {
      setBusy(null);
    }
  };

  const stop = async () => {
    setBusy('stop');
    setError(null);
    try {
      const next = await stopAiModel();
      setStatus(next);
      onToast('托管模型已停止', 'success');
    } catch (err) {
      const text = errorMessage(err, '停止模型失败');
      setError(text);
      onToast(text, 'error');
    } finally {
      setBusy(null);
    }
  };

  const runtime = status ? runtimeStatus(status) : null;
  const usableModels = status?.models.filter((model) => !model.is_mmproj) ?? [];
  const mmprojCount = status?.models.filter((model) => model.is_mmproj).length ?? 0;
  const canStart = Boolean(status?.llama_exe && status && !status.running && usableModels.length > 0);

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">本地 AI</h1>
          <p className="page-subtitle">按需调用本机 llama.cpp 模型生成项目洞察，无需联网、不上传项目数据</p>
        </div>
        <div className="page-header__controls">
          <button
            type="button"
            className="btn btn--secondary btn--sm"
            onClick={() => void refresh()}
            disabled={busy !== null}
          >
            <IconRefresh size={14} /> 刷新状态
          </button>
        </div>
      </header>

      {error ? (
        <div className="inline-error" role="alert">
          <IconAlert size={15} /> <span>{error}</span>
        </div>
      ) : null}

      <section className="settings-card settings-card--narrow">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">运行状态</h2>
            <p className="settings-card__desc">
              按需启动：仅在项目详情点击「AI 洞察」时才拉起模型，平时不占用显存与内存。
            </p>
          </div>
          <span className="settings-card__icon">
            <IconCpu size={17} />
          </span>
        </div>

        {loading && !status ? (
          <div className="settings-empty">正在检测本地 AI 环境…</div>
        ) : status && runtime ? (
          <>
            <div className="ai-status-grid">
              <div className="ai-status-chip" title={status.llama_exe ?? '未找到 llama-server.exe'}>
                <span className="ai-status-chip__label">llama-server 可执行文件</span>
                <span className={`ai-status-chip__value ai-status-chip__value--${status.llama_exe ? 'ok' : 'warn'}`}>
                  {status.llama_exe ? '已找到路径' : '未找到'} ·{' '}
                  <span className="ai-status-chip__path">{status.llama_exe ?? '请配置 llama-server.exe 路径'}</span>
                </span>
              </div>
              <div className="ai-status-chip">
                <span className="ai-status-chip__label">服务状态</span>
                <span className={`ai-status-chip__value ai-status-chip__value--${runtime.tone}`}>
                  {runtime.text}
                </span>
              </div>
              <div className="ai-status-chip" title={status.models_dir}>
                <span className="ai-status-chip__label">模型目录（默认 {DEFAULT_MODELS_DIR}）</span>
                <span className="ai-status-chip__value ai-status-chip__value--muted mono">
                  {status.models_dir || DEFAULT_MODELS_DIR} · {usableModels.length} 个可用模型
                  {mmprojCount > 0 ? ` · ${mmprojCount} 个 mmproj` : ''}
                </span>
              </div>
              <div className="ai-status-chip">
                <span className="ai-status-chip__label">当前模型</span>
                <span className={`ai-status-chip__value ai-status-chip__value--${status.selected_model ? 'ok' : 'muted'}`}>
                  {status.selected_model ?? '未选择'}
                </span>
              </div>
            </div>

            {status.llama_exe === null ? (
              <div className="settings-warning ai-hint">
                <IconAlert size={16} />
                <div>
                  <strong>尚未找到 llama-server 可执行文件</strong>
                  <p>
                    请在下方「本地 AI 设置」中填写 <code>llama-server.exe</code> 的完整路径，或将可执行文件加入 PATH。
                    模型文件请放在 <code>{DEFAULT_MODELS_DIR}</code>，它们会保留在原目录，不会被复制进 Pulseboard 便携缓存。
                  </p>
                </div>
              </div>
            ) : null}

            {status.models.length === 0 ? (
              <div className="settings-warning ai-hint">
                <IconAlert size={16} />
                <div>
                  <strong>模型目录中未发现 GGUF 模型</strong>
                  <p>
                    请将 <code>.gguf</code> 模型文件放入 <code>{status.models_dir || DEFAULT_MODELS_DIR}</code> 后点击「刷新状态」。
                    模型始终留在 <code>{DEFAULT_MODELS_DIR}</code>，不会复制进便携缓存；迁移程序时请单独拷贝该目录。
                  </p>
                </div>
              </div>
            ) : null}
          </>
        ) : null}
      </section>

      <section className="settings-card settings-card--narrow">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">本地 AI 设置</h2>
            <p className="settings-card__desc">
              配置可执行文件、模型目录与推理参数；模型文件与可执行文件均保留在原位置，不随便携缓存复制。
            </p>
          </div>
        </div>

        {draft ? (
          <>
            <div className="rule-fields">
              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-enabled">启用按需推理</label>
                  <p>按需启动：仅点击 AI 洞察时才拉起模型，不会在程序启动时常驻进程。</p>
                </div>
                <button
                  id="ai-enabled"
                  type="button"
                  role="switch"
                  aria-checked={draft.enabled}
                  className={`toggle-switch ${draft.enabled ? 'toggle-switch--on' : ''}`}
                  onClick={() => updateField('enabled', !draft.enabled)}
                >
                  <span className="toggle-switch__track">
                    <span className="toggle-switch__thumb" />
                  </span>
                  <span>{draft.enabled ? '已开启' : '已关闭'}</span>
                </button>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-llama-exe">llama-server 可执行文件</label>
                  <p>留空则自动检测 PATH 与常见安装位置，也可直接填写绝对路径。</p>
                </div>
                <div className="ai-field__control">
                  <input
                    id="ai-llama-exe"
                    className="text-input mono"
                    type="text"
                    value={draft.llama_exe}
                    onChange={(event) => updateField('llama_exe', event.target.value)}
                    placeholder={status?.llama_exe ?? '例如 D:\\llama.cpp\\llama-server.exe'}
                  />
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-models-dir">模型目录</label>
                  <p>默认 <code>{DEFAULT_MODELS_DIR}</code>；模型保留在此目录，不会复制进便携缓存。</p>
                </div>
                <div className="ai-field__control">
                  <input
                    id="ai-models-dir"
                    className="text-input mono"
                    type="text"
                    value={draft.models_dir}
                    onChange={(event) => updateField('models_dir', event.target.value)}
                    placeholder={DEFAULT_MODELS_DIR}
                  />
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-model">当前模型</label>
                  <p>仅列出 GGUF 主模型；mmproj 视觉投影文件会自动忽略，无需手动选择。</p>
                </div>
                <div className="ai-field__control">
                  <div className="select-wrap">
                    <select
                      id="ai-model"
                      value={draft.model}
                      onChange={(event) => updateField('model', event.target.value)}
                      disabled={status?.models.length === 0}
                    >
                      <option value="">未选择模型</option>
                      {status?.models.map((model) => (
                        <option key={model.path} value={model.name} disabled={model.is_mmproj}>
                          {model.name} · {formatModelSize(model.size_bytes)}
                          {model.is_mmproj ? '（mmproj，不可选）' : ''}
                        </option>
                      ))}
                      {draft.model && !status?.models.some((model) => model.name === draft.model) ? (
                        <option value={draft.model}>{draft.model}（未在当前目录找到）</option>
                      ) : null}
                    </select>
                  </div>
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-port">服务端口</label>
                  <p>本地 llama-server 监听端口；如与外部服务冲突请更换。</p>
                </div>
                <div className="number-input-wrap">
                  <input
                    id="ai-port"
                    className="text-input num"
                    type="number"
                    min={1}
                    max={65535}
                    value={draft.port}
                    onChange={(event) => updateField('port', event.target.value)}
                  />
                  <span className="number-input-wrap__unit">端口</span>
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-context-size">上下文长度</label>
                  <p>单次推理可用的上下文 token 数，越大越占内存 / 显存。</p>
                </div>
                <div className="number-input-wrap">
                  <input
                    id="ai-context-size"
                    className="text-input num"
                    type="number"
                    min={512}
                    max={262144}
                    value={draft.context_size}
                    onChange={(event) => updateField('context_size', event.target.value)}
                  />
                  <span className="number-input-wrap__unit">tokens</span>
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-n-gpu-layers">GPU 卸载层数</label>
                  <p>卸载到 GPU 的层数；0 表示纯 CPU 推理，数值越大通常越快。</p>
                </div>
                <div className="number-input-wrap">
                  <input
                    id="ai-n-gpu-layers"
                    className="text-input num"
                    type="number"
                    min={0}
                    max={999}
                    value={draft.n_gpu_layers}
                    onChange={(event) => updateField('n_gpu_layers', event.target.value)}
                  />
                  <span className="number-input-wrap__unit">层</span>
                </div>
              </div>
            </div>

            <div className="settings-card__footer">
              <button
                type="button"
                className="btn btn--primary"
                onClick={() => void save()}
                disabled={busy !== null}
              >
                {busy === 'save' ? <span className="spinner spinner--sm" /> : <IconCheck size={15} />}
                保存配置
              </button>
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => void start()}
                disabled={busy !== null || !canStart}
                title={!status?.llama_exe || usableModels.length === 0 ? '请先配置可执行文件并选择模型' : undefined}
              >
                {busy === 'start' ? <span className="spinner spinner--sm" /> : <IconPlay size={14} />}
                启动模型
              </button>
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => void stop()}
                disabled={busy !== null || !status?.managed}
                title={!status?.managed ? '仅可停止由 Pulseboard 托管的模型服务' : undefined}
              >
                {busy === 'stop' ? <span className="spinner spinner--sm" /> : <IconStop size={14} />}
                停止模型
              </button>
              <span className="settings-footnote">保存后可在项目详情点击「AI 洞察」按需拉起模型。</span>
            </div>
          </>
        ) : (
          <div className="settings-empty">正在加载本地 AI 配置…</div>
        )}
      </section>
    </div>
  );
}
