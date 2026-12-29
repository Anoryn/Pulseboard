import { useEffect, useState } from 'react';
import {
  errorMessage,
  getAiStatus,
  startAiModel,
  stopAiModel,
  type AiConfig,
  type AiStatus,
} from '../lib/api';
import {
  IconAlert,
  IconCheck,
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

type BusyAction = 'save' | 'start' | 'stop' | null;

const DEFAULT_MODELS_DIR = 'E:\\AIModels';

function formatModelSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '未知大小';
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GiB`;
  return `${Math.max(1, Math.round(bytes / 1024 ** 2))} MiB`;
}

function runtimeStatus(status: AiStatus): { text: string; tone: 'ok' | 'warn' | 'muted' } {
  if (status.running && status.managed && status.ready) {
    return { text: '已就绪', tone: 'ok' };
  }
  if (status.running && status.managed) {
    return { text: '正在启动', tone: 'warn' };
  }
  if (status.ready) return { text: '已连接本机服务', tone: 'ok' };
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
  const [changes, setChanges] = useState<Partial<AiDraft>>({});
  const [advanced, setAdvanced] = useState(false);
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [refreshId, setRefreshId] = useState(0);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<BusyAction>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const initial = toDraft(config);
  const draft = { ...initial, ...changes };
  const dirty = draft.enabled
    ? (Object.keys(changes) as Array<keyof AiDraft>).some((key) => draft[key] !== initial[key])
    : config.enabled;

  // Status checks inspect disk and probe the local port. Only run them for an open,
  // enabled panel. A status failure is independent of a successful configuration save.
  const savedSettings = JSON.stringify(initial);
  useEffect(() => {
    if (!draft.enabled) {
      setStatus(null);
      setStatusError(null);
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setStatusError(null);
    void getAiStatus()
      .then((next) => { if (!cancelled) setStatus(next); })
      .catch((err) => {
        if (cancelled) return;
        setStatus(null);
        setStatusError(errorMessage(err, '无法读取本地 AI 状态'));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => { cancelled = true; };
  }, [draft.enabled, savedSettings, refreshId]);

  useEffect(() => {
    if (!draft.enabled || !status?.managed || busy || loading) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void getAiStatus().then((next) => {
        if (!cancelled) setStatus(next);
      }).catch(() => {
        if (!cancelled) setStatusError('无法更新模型状态，请刷新重试。');
      });
    }, status.ready ? 30_000 : 2_000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [draft.enabled, status, busy, loading]);

  const update = (fields: Partial<AiDraft>) => {
    setChanges((prev) => {
      const edits = { ...prev, ...fields };
      for (const key of Object.keys(edits) as Array<keyof AiDraft>) {
        if (edits[key] === initial[key]) delete edits[key];
      }
      return edits;
    });
    setError(null);
  };

  const save = async () => {
    // Turning off AI only changes the switch. Never save hidden drafts.
    const next = draft.enabled ? toConfig(draft) : { ...config, enabled: false };
    const invalid = next.enabled ? validate(next) : null;
    if (invalid) {
      setAdvanced(true);
      setError(invalid);
      return;
    }
    setBusy('save');
    setError(null);
    try {
      await onSaveAiConfig(next);
      setChanges({});
      onToast('本地 AI 配置已保存');
    } catch (err) {
      setError(errorMessage(err, '保存配置失败'));
    } finally {
      setBusy(null);
    }
  };

  const controlModel = async (action: 'start' | 'stop') => {
    setBusy(action);
    setError(null);
    setStatusError(null);
    try {
      const next = await (action === 'start' ? startAiModel() : stopAiModel());
      setStatus(next);
      onToast(action === 'stop' ? '本地模型已停止' : next.ready ? '本地模型已就绪' : '本地模型启动中');
    } catch (err) {
      setError(errorMessage(err, '模型操作失败'));
    } finally {
      setBusy(null);
    }
  };

  const runtime = status && runtimeStatus(status);
  const usableModels = status?.models ?? [];
  const external = status?.ready && !status.managed;
  const directoryChanged = (draft.models_dir.trim() || DEFAULT_MODELS_DIR) !== initial.models_dir;
  const showModel = status && status.models_dir === initial.models_dir && !external && !directoryChanged
    && (usableModels.length > 0 || draft.model);
  const resolvedModel = draft.model === initial.model ? status?.selected_model : null;
  const canStart = !dirty && config.enabled && status && !status.running && status.llama_exe && status.selected_model;

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">本地 AI</h1>
          <p className="page-subtitle">在项目详情中生成摘要和下一步建议。项目扫描可独立使用。</p>
        </div>
      </header>

      <section className="settings-card">
        <fieldset className="settings-fields" disabled={busy !== null} aria-label="本地 AI 设置">
          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="ai-enabled">启用本地 AI</label>
              <p>{draft.enabled
                ? '仅连接本机服务。生成时会使用项目状态、提交摘要、最多 12 条待办和已保存的备注。'
                : config.enabled ? '保存后将停止由 Pulseboard 启动的模型，保留已保存的模型配置。'
                : '开启后可配置模型，生成摘要时才会按需启动。'}</p>
            </div>
            <button
              id="ai-enabled"
              type="button"
              role="switch"
              aria-checked={draft.enabled}
              className={`toggle-switch ${draft.enabled ? 'toggle-switch--on' : ''}`}
              onClick={() => {
                setAdvanced(false);
                update({ enabled: !draft.enabled });
              }}
            >
              <span className="toggle-switch__track"><span className="toggle-switch__thumb" /></span>
              <span>{draft.enabled ? '已开启' : '已关闭'}</span>
            </button>
          </div>

          {draft.enabled && <>
            <div className="rule-field ai-runtime">
              <div className="rule-field__info" role="status">
                <strong className={`ai-runtime__${runtime?.tone ?? 'muted'}`}>
                  {loading ? '正在检测本地 AI 环境…' : runtime?.text ?? '状态未知'}
                </strong>
                {!loading && status && <p>{external
                  ? '当前模型由已连接的本机服务提供。'
                  : status.managed ? '空闲 5 分钟或退出应用后自动停止。'
                  : directoryChanged ? '保存新目录后将重新检测对话模型。'
                  : !status.llama_exe ? '请在「程序和模型目录」中指定 llama.exe 或 llama-server.exe。'
                  : !status.selected_model ? '未找到可用模型，请检查模型目录或重新选择对话模型。'
                  : '可在项目详情中按需启动，也可手动启动。'}</p>}
              </div>
              <div className="input-row">
                <button type="button" className="btn btn--secondary btn--sm" disabled={loading}
                  onClick={() => { setError(null); setRefreshId((id) => id + 1); }}>
                  <IconRefresh size={14} className={loading ? 'spin' : undefined} /> 刷新状态
                </button>
                {status?.managed ? (
                  <button type="button" className="btn btn--secondary btn--sm" disabled={loading}
                    onClick={() => void controlModel('stop')}>
                    <IconStop size={14} /> {busy === 'stop' ? '正在停止…' : '停止模型'}
                  </button>
                ) : canStart && (
                  <button type="button" className="btn btn--secondary btn--sm" disabled={loading}
                    onClick={() => void controlModel('start')}>
                    <IconPlay size={14} /> {busy === 'start' ? '正在启动…' : '启动模型'}
                  </button>
                )}
              </div>
            </div>
            {statusError && <div className="inline-error" role="alert"><IconAlert size={15} />{statusError}</div>}

            <details className="ai-options">
              <summary>程序和模型目录</summary>
              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-llama-exe">llama.cpp 程序路径</label>
                  <p>留空时自动查找，也可以填写完整路径。</p>
                </div>
                <div className="ai-field__control">
                  <input
                    id="ai-llama-exe"
                    className="text-input mono"
                    type="text"
                    value={draft.llama_exe}
                    onChange={(event) => update({ llama_exe: event.target.value })}
                    autoComplete="off"
                    placeholder={status?.llama_exe ?? '例如 D:\\llama.cpp\\llama-server.exe'}
                  />
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-models-dir">模型目录</label>
                  <p>模型文件保留在原处。更换目录后请先保存。</p>
                </div>
                <div className="ai-field__control">
                  <input
                    id="ai-models-dir"
                    className="text-input mono"
                    type="text"
                    value={draft.models_dir}
                    onChange={(event) => {
                      const models_dir = event.target.value;
                      update({ models_dir, model: models_dir === initial.models_dir ? initial.model : '' });
                    }}
                    placeholder={DEFAULT_MODELS_DIR}
                  />
                </div>
              </div>
            </details>

            {showModel && (
              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-model">当前模型</label>
                  <p>{!draft.model && resolvedModel
                    ? `自动选择 · ${resolvedModel}`
                    : `已找到 ${usableModels.length} 个对话模型。`}</p>
                </div>
                <div className="ai-field__control">
                  <div className="select-wrap">
                    <select
                      id="ai-model"
                      disabled={loading}
                      value={draft.model}
                      onChange={(event) => update({ model: event.target.value })}
                    >
                      <option value="">自动选择</option>
                      {usableModels.map((model) => (
                        <option key={model.path} value={draft.model === model.name ? model.name : model.path}>
                          {model.name} · {formatModelSize(model.size_bytes)}
                        </option>
                      ))}
                      {draft.model && !usableModels.some((model) => model.name === draft.model || model.path === draft.model) ? (
                        <option value={draft.model}>{resolvedModel || `${draft.model.split(/[\\/]/).pop()}（未找到）`}</option>
                      ) : null}
                    </select>
                  </div>
                </div>
              </div>
            )}

            <details className="ai-options" open={advanced}
              onToggle={(event) => setAdvanced(event.currentTarget.open)}>
              <summary>高级设置</summary>
              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-port">服务端口</label>
                  <p>仅连接本机（127.0.0.1）。端口被占用时可更换。</p>
                </div>
                <div className="number-input-wrap">
                  <input
                    id="ai-port"
                    className="text-input num"
                    type="number"
                    min={1}
                    max={65535}
                    value={draft.port}
                    onChange={(event) => update({ port: event.target.value })}
                  />
                  <span className="number-input-wrap__unit">端口</span>
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-context-size">上下文长度</label>
                  <p>决定单次可处理的文本长度。数值越大，占用的内存越多。</p>
                </div>
                <div className="number-input-wrap">
                  <input
                    id="ai-context-size"
                    className="text-input num"
                    type="number"
                    min={512}
                    max={262144}
                    value={draft.context_size}
                    onChange={(event) => update({ context_size: event.target.value })}
                  />
                  <span className="number-input-wrap__unit">tokens</span>
                </div>
              </div>

              <div className="rule-field">
                <div className="rule-field__info">
                  <label htmlFor="ai-n-gpu-layers">GPU 卸载层数</label>
                  <p>设为 0 时只使用 CPU。增加层数通常会占用更多显存。</p>
                </div>
                <div className="number-input-wrap">
                  <input
                    id="ai-n-gpu-layers"
                    className="text-input num"
                    type="number"
                    min={0}
                    max={999}
                    value={draft.n_gpu_layers}
                    onChange={(event) => update({ n_gpu_layers: event.target.value })}
                  />
                  <span className="number-input-wrap__unit">层</span>
                </div>
              </div>
            </details>
          </>}
        </fieldset>

        {error && <div className="inline-error" role="alert"><IconAlert size={15} />{error}</div>}
        {dirty && (
          <div className="settings-card__footer">
            <button type="button" className="btn btn--primary" onClick={() => void save()} disabled={busy !== null}>
              <IconCheck size={15} /> {busy === 'save' ? '保存中…' : '保存配置'}
            </button>
            <button type="button" className="btn btn--secondary" disabled={busy !== null}
              onClick={() => { setChanges({}); setError(null); setAdvanced(false); }}>
              撤销修改
            </button>
            <span className="settings-footnote">有未保存的修改</span>
          </div>
        )}
      </section>
    </div>
  );
}
