import { useEffect, useState } from 'react';
import {
  getAiStatus,
  startAiModel,
  stopAiModel,
  type AiConfig,
  type AiStatus,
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
  config: AiConfig;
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
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GiB`;
  return `${Math.max(1, Math.round(bytes / 1024 ** 2))} MiB`;
}

function runtimeStatus(status: AiStatus): { text: string; tone: 'ok' | 'warn' | 'muted' } {
  if (status.running && status.managed && status.ready) {
    return { text: '由 Pulseboard 托管，就绪', tone: 'ok' };
  }
  if (status.running && status.managed) {
    return { text: '由 Pulseboard 托管，启动中', tone: 'warn' };
  }
  if (status.ready) return { text: '外部服务已就绪', tone: 'ok' };
  if (status.running) return { text: '端口已占用，服务未就绪', tone: 'warn' };
  return { text: '未启动', tone: 'muted' };
}

function toDraft(config: AiConfig): AiDraft {
  return {
    enabled: config.enabled,
    llama_exe: config.llama_exe ?? '',
    models_dir: config.models_dir || DEFAULT_MODELS_DIR,
    model: config.model ?? '',
    port: String(config.port),
    context_size: String(config.context_size),
    n_gpu_layers: String(config.n_gpu_layers),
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
    n_gpu_layers: draft.n_gpu_layers.trim() ? Number(draft.n_gpu_layers) : NaN,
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

export function AiSettings({ config, onSaveAiConfig, onToast }: AiSettingsProps) {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [draft, setDraft] = useState<AiDraft>(() => toDraft(config));
  const [dirty, setDirty] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<BusyAction>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    void getAiStatus()
      .then((next) => { if (!cancelled) setStatus(next); })
      .catch((err) => {
        if (!cancelled) setError(errorMessage(err, '无法读取本地 AI 状态'));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Keep an open settings page in sync after idle shutdown, without polling
  // when the model is off or an action is pending.
  useEffect(() => {
    if (!status?.managed || busy) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void getAiStatus().then((next) => {
        if (!cancelled) setStatus(next);
      }).catch(() => {
        if (!cancelled) setError('无法更新托管服务状态，请刷新重试');
      });
    }, status.ready ? 30_000 : 2_000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [status, busy]);

  const updateField = <K extends keyof AiDraft>(key: K, value: AiDraft[K]) => {
    setDraft((prev) => ({ ...prev, [key]: value }));
    setDirty(true);
  };

  const refresh = async () => {
    setBusy('refresh');
    setError(null);
    try {
      setStatus(await getAiStatus());
      onToast('本地 AI 状态已刷新', 'success');
    } catch (err) {
      setError(errorMessage(err, '刷新状态失败'));
    } finally {
      setBusy(null);
    }
  };

  const save = async () => {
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
      setDraft(toDraft(saved));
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
  const usableModels = status?.models ?? [];
  const startHint = dirty ? '请先保存配置'
    : !config.enabled ? '启用按需推理并保存后，才可启动模型'
    : status?.running ? '服务已在运行'
    : !status?.llama_exe ? '请配置 llama.cpp 可执行文件'
    : !status.selected_model ? '请先选择可用的对话模型' : '';

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">本地 AI</h1>
          <p className="page-subtitle">可选功能。项目扫描和状态判定始终由本地规则完成。</p>
        </div>
        <div className="page-header__controls">
          <button
            type="button"
            className="btn btn--secondary btn--sm"
            onClick={() => void refresh()}
            disabled={loading || busy !== null}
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
              点击「启动模型」或「AI 洞察」后加载。托管模型空闲 5 分钟或退出应用后自动停止。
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
              <div className="ai-status-chip" title={status.llama_exe ?? '未找到 llama.exe 或 llama-server.exe'}>
                <span className="ai-status-chip__label">llama.cpp 可执行文件</span>
                <span className={`ai-status-chip__value ai-status-chip__value--${status.llama_exe ? 'ok' : 'warn'}`}>
                  {status.llama_exe ? '已检测到' : '未找到'}
                  <span className="ai-status-chip__path">{status.llama_exe ?? '填写 llama.exe 或 llama-server.exe 路径'}</span>
                </span>
              </div>
              <div className="ai-status-chip">
                <span className="ai-status-chip__label">服务状态</span>
                <span className={`ai-status-chip__value ai-status-chip__value--${runtime.tone}`}>
                  {runtime.text}
                </span>
              </div>
              <div className="ai-status-chip" title={status.models_dir}>
                <span className="ai-status-chip__label">模型目录</span>
                <span className="ai-status-chip__value ai-status-chip__value--muted mono">
                  {status.models_dir || DEFAULT_MODELS_DIR} · {usableModels.length} 个对话模型
                </span>
              </div>
              <div className="ai-status-chip">
                <span className="ai-status-chip__label">当前模型</span>
                <span className={`ai-status-chip__value ai-status-chip__value--${status.selected_model ? 'ok' : 'muted'}`}>
                  {status.selected_model ?? '未选择'}
                </span>
              </div>
            </div>

            {status.llama_exe === null && !status.ready ? (
              <div className="settings-warning ai-hint">
                <IconAlert size={16} />
                <div>
                  <strong>尚未找到 llama.cpp 可执行文件</strong>
                  <p>
                    请在下方填写 <code>llama.exe</code> 或 <code>llama-server.exe</code> 的完整路径。
                  </p>
                </div>
              </div>
            ) : null}

            {usableModels.length === 0 && !status.ready ? (
              <div className="settings-warning ai-hint">
                <IconAlert size={16} />
                <div>
                  <strong>未发现 GGUF 对话模型</strong>
                  <p>
                    请将 <code>.gguf</code> 模型文件放入 <code>{status.models_dir || DEFAULT_MODELS_DIR}</code> 后点击「刷新状态」。
                    视觉投影、嵌入和重排文件不会列为对话模型。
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
              仅连接 127.0.0.1。分析时会向该端口的本地服务发送项目状态、提交摘要、待办样例和已保存的备注。
            </p>
          </div>
        </div>

        <fieldset className="ai-fields" disabled={busy !== null || loading}>
            <div className="rule-fields">
              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-enabled">启用按需推理</label>
                  <p>关闭并保存后会停止由 Pulseboard 启动的服务。</p>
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
                  <label htmlFor="ai-llama-exe">llama.cpp 可执行文件</label>
                  <p>留空则自动检测 PATH 与常见安装位置，也可直接填写绝对路径。</p>
                </div>
                <div className="ai-field__control">
                  <input
                    id="ai-llama-exe"
                    className="text-input mono"
                    type="text"
                    value={draft.llama_exe}
                    onChange={(event) => updateField('llama_exe', event.target.value)}
                    autoComplete="off"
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
                    onChange={(event) => {
                      const models_dir = event.target.value;
                      setDraft((prev) => ({ ...prev, models_dir, model: '' }));
                      setDirty(true);
                    }}
                    placeholder={DEFAULT_MODELS_DIR}
                  />
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-model">当前模型</label>
                  <p>{(draft.models_dir.trim() || DEFAULT_MODELS_DIR) !== status?.models_dir && status
                    ? '保存新目录后将重新检测对话模型。'
                    : '自动选择优先使用对话模型，忽略视觉投影、嵌入和重排文件。'}</p>
                </div>
                <div className="ai-field__control">
                  <div className="select-wrap">
                    <select
                      id="ai-model"
                      value={draft.model}
                      onChange={(event) => updateField('model', event.target.value)}
                      disabled={!status || (draft.models_dir.trim() || DEFAULT_MODELS_DIR) !== status.models_dir || (!usableModels.length && !draft.model)}
                    >
                      <option value="">自动选择</option>
                      {usableModels.map((model) => (
                        <option key={model.path} value={draft.model === model.name ? model.name : model.path}>
                          {model.name} · {formatModelSize(model.size_bytes)}
                        </option>
                      ))}
                      {draft.model && !usableModels.some((model) => model.name === draft.model || model.path === draft.model) ? (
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
                disabled={busy !== null || !!startHint}
                title={startHint || undefined}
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
              <span className="settings-footnote">{dirty ? '有未保存的修改' : startHint || '也可从项目详情启动推理。'}</span>
            </div>
        </fieldset>
      </section>
    </div>
  );
}
