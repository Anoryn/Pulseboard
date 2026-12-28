import { useEffect, useState } from 'react';
import { pickProjectFolder, type AppConfig, type DashboardData } from '../lib/api';
import { normalizeInputPath } from '../lib/format';
import {
  IconAlert,
  IconExternal,
  IconFolder,
  IconFolderOpen,
  IconPlus,
  IconTrash,
  IconWarning,
} from '../lib/icons';

interface SettingsProps {
  data: DashboardData;
  warnings: string[];
  onSaveConfig: (config: AppConfig, notice: string, rescan?: boolean) => Promise<void>;
  onReveal: (path: string) => void;
}

const INTERVAL_PRESETS = [60, 300, 900, 1800];

function isWindowsAbsolutePath(path: string): boolean {
  return /^[A-Za-z]:\\/.test(path) || /^\\\\[^\\]+\\[^\\]+/.test(path);
}

export function Settings({ data, warnings, onSaveConfig, onReveal }: SettingsProps) {
  const { config } = data;

  const { roots, ignore: { names, paths } } = config;
  const [interval, setInterval] = useState<string>(String(config.refresh_interval_sec));

  const [rootInput, setRootInput] = useState('');
  const [nameInput, setNameInput] = useState('');
  const [pathInput, setPathInput] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setInterval(String(config.refresh_interval_sec));
  }, [config.refresh_interval_sec]);

  const persist = async (next: AppConfig, notice: string, rescan = true): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      await onSaveConfig(next, notice, rescan);
      return true;
    } catch (err) {
      setError(err instanceof Error ? err.message : '保存配置失败');
      return false;
    } finally {
      setBusy(false);
    }
  };

  const browse = async () => {
    setBusy(true);
    setError(null);
    try {
      const folder = await pickProjectFolder();
      if (folder) setRootInput(folder);
    } catch (err) {
      setError(err instanceof Error ? err.message : '无法选择目录');
    } finally {
      setBusy(false);
    }
  };

  const addRoot = async () => {
    const cleaned = normalizeInputPath(rootInput);
    if (!cleaned || !isWindowsAbsolutePath(cleaned)) {
      setError('请输入有效的 Windows 根目录绝对路径，例如 D:\\Projects');
      return;
    }
    if (roots.some((item) => normalizeInputPath(item).toLowerCase() === cleaned.toLowerCase())) {
      setError('该根目录已存在，请勿重复添加');
      return;
    }
    const ok = await persist(
      { ...config, roots: [...roots, cleaned] },
      '根目录已添加并保存',
    );
    if (ok) setRootInput('');
  };

  const removeRoot = async (target: string) => {
    await persist(
      { ...config, roots: roots.filter((item) => item !== target) },
      '根目录已移除并保存',
    );
  };

  const addIgnoreName = async () => {
    const cleaned = nameInput.trim();
    if (!cleaned) {
      setError('请输入要忽略的目录或文件名');
      return;
    }
    if (names.some((item) => item.toLowerCase() === cleaned.toLowerCase())) {
      setError('该忽略名称已存在');
      return;
    }
    const ok = await persist(
      { ...config, ignore: { ...config.ignore, names: [...names, cleaned] } },
      '忽略名称已保存',
    );
    if (ok) setNameInput('');
  };

  const removeIgnoreName = async (target: string) => {
    await persist(
      { ...config, ignore: { ...config.ignore, names: names.filter((item) => item !== target) } },
      '忽略名称已移除并保存',
    );
  };

  const addIgnorePath = async () => {
    const cleaned = normalizeInputPath(pathInput);
    if (!cleaned || !isWindowsAbsolutePath(cleaned)) {
      setError('请输入要忽略的 Windows 绝对路径，例如 D:\\Projects\\Temp');
      return;
    }
    if (paths.some((item) => normalizeInputPath(item).toLowerCase() === cleaned.toLowerCase())) {
      setError('该忽略路径已存在');
      return;
    }
    const ok = await persist(
      { ...config, ignore: { ...config.ignore, paths: [...paths, cleaned] } },
      '忽略路径已保存',
    );
    if (ok) setPathInput('');
  };

  const removeIgnorePath = async (target: string) => {
    await persist(
      { ...config, ignore: { ...config.ignore, paths: paths.filter((item) => item !== target) } },
      '忽略路径已移除并保存',
    );
  };

  const saveInterval = async () => {
    const parsed = Number(interval);
    if (!Number.isInteger(parsed) || parsed < 10 || parsed > 86400) {
      setError('刷新间隔需为 10 ~ 86400 之间的整数秒');
      return;
    }
    await persist({ ...config, refresh_interval_sec: parsed }, '刷新间隔已保存', false);
  };

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">根目录与忽略</h1>
          <p className="page-subtitle">配置自动发现的项目目录、跳过规则与后台刷新节奏</p>
        </div>
      </header>

      {warnings.length > 0 ? (
        <div className="settings-warning">
          <IconWarning size={17} />
          <div>
            <strong>扫描与存储提醒</strong>
            {warnings.map((warning, index) => (
              <p key={`${warning}-${index}`}>{warning}</p>
            ))}
          </div>
        </div>
      ) : null}

      {error ? (
        <div className="inline-error" role="alert">
          <IconAlert size={15} /> <span>{error}</span>
        </div>
      ) : null}

      <section className="settings-card">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">项目根目录</h2>
            <p className="settings-card__desc">
              添加后自动扫描子目录，嵌套项目只显示最外层。
            </p>
          </div>
          <span className="settings-card__count num">{roots.length} 个目录</span>
        </div>

        <div className="input-row">
          <div className="text-input text-input--with-icon">
            <IconFolder size={15} />
            <input
              type="text"
              value={rootInput}
              onChange={(event) => setRootInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !busy && !event.nativeEvent.isComposing) void addRoot();
              }}
              placeholder="输入 Windows 路径，例如 D:\Projects"
              aria-label="添加项目根目录"
            />
          </div>
          <button type="button" className="btn btn--secondary" onClick={() => void browse()} disabled={busy}>
            <IconFolderOpen size={15} /> 浏览
          </button>
          <button type="button" className="btn btn--primary" onClick={() => void addRoot()} disabled={busy}>
            <IconPlus size={15} /> 添加
          </button>
        </div>

        {roots.length > 0 ? (
          <ul className="path-list">
            {roots.map((root) => (
              <li className="path-list__item" key={root}>
                <span className="path-list__icon">
                  <IconFolderOpen size={15} />
                </span>
                <span className="path-list__text" title={root}>
                  {root}
                </span>
                <button
                  type="button"
                  className="icon-btn"
                  title="在资源管理器中打开"
                  onClick={() => onReveal(root)}
                >
                  <IconExternal size={14} />
                </button>
                <button
                  type="button"
                  className="icon-btn icon-btn--danger"
                  title="移除根目录"
                  onClick={() => void removeRoot(root)}
                  disabled={busy}
                >
                  <IconTrash size={14} />
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <div className="settings-empty">尚未添加根目录。添加后即可自动采集项目信息。</div>
        )}
      </section>

      <section className="settings-card">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">忽略规则</h2>
            <p className="settings-card__desc">
              按名称或绝对路径跳过项目、目录和文件。Git 未提交数按整个仓库统计。
            </p>
          </div>
        </div>

        <div className="settings-two-col">
          <div className="settings-subcard">
            <label className="field-label" htmlFor="ignore-name-input">
              忽略目录 / 文件名
            </label>
            <p className="field-hint">任意层级命中该名称即跳过，如 sandbox、archive</p>
            <div className="input-row">
              <input
                id="ignore-name-input"
                className="text-input"
                type="text"
                value={nameInput}
                onChange={(event) => setNameInput(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !busy && !event.nativeEvent.isComposing) void addIgnoreName();
                }}
                placeholder="例如 sandbox"
              />
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => void addIgnoreName()}
                disabled={busy}
              >
                <IconPlus size={14} /> 添加
              </button>
            </div>
            <div className="chip-list">
              {names.length > 0 ? (
                names.map((name) => (
                  <span className="removable-chip" key={name}>
                    {name}
                    <button
                      type="button"
                      onClick={() => void removeIgnoreName(name)}
                      disabled={busy}
                      title={`移除 ${name}`}
                      aria-label={`移除忽略名称 ${name}`}
                    >
                      ×
                    </button>
                  </span>
                ))
              ) : (
                <span className="text-muted">暂无忽略名称</span>
              )}
            </div>
          </div>

          <div className="settings-subcard">
            <label className="field-label" htmlFor="ignore-path-input">
              忽略绝对路径
            </label>
            <p className="field-hint">精确跳过指定的绝对路径，不递归其中内容</p>
            <div className="input-row">
              <input
                id="ignore-path-input"
                className="text-input"
                type="text"
                value={pathInput}
                onChange={(event) => setPathInput(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !busy && !event.nativeEvent.isComposing) void addIgnorePath();
                }}
                placeholder="例如 D:\Projects\Temp"
              />
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => void addIgnorePath()}
                disabled={busy}
              >
                <IconPlus size={14} /> 添加
              </button>
            </div>
            <div className="chip-list chip-list--column">
              {paths.length > 0 ? (
                paths.map((path) => (
                  <span className="removable-chip removable-chip--path" key={path} title={path}>
                    <span className="removable-chip__text">{path}</span>
                    <button
                      type="button"
                      onClick={() => void removeIgnorePath(path)}
                      disabled={busy}
                      title={`移除 ${path}`}
                      aria-label={`移除忽略路径 ${path}`}
                    >
                      ×
                    </button>
                  </span>
                ))
              ) : (
                <span className="text-muted">暂无忽略路径</span>
              )}
            </div>
          </div>
        </div>
      </section>

      <section className="settings-card">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">定时刷新间隔</h2>
            <p className="settings-card__desc">后台按此间隔执行增量扫描，仅重新采集发生变化的项目。</p>
          </div>
        </div>
        <div className="input-row">
          <div className="number-input-wrap">
            <input
              className="text-input num"
              type="number"
              min={10}
              max={86400}
              value={interval}
              onChange={(event) => setInterval(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !busy && !event.nativeEvent.isComposing) void saveInterval();
              }}
              aria-label="刷新间隔秒数"
            />
            <span className="number-input-wrap__unit">秒</span>
          </div>
          <div className="preset-group">
            {INTERVAL_PRESETS.map((preset) => (
              <button
                key={preset}
                type="button"
                className={`preset-chip num ${Number(interval) === preset ? 'preset-chip--active' : ''}`}
                onClick={() => setInterval(String(preset))}
              >
                {preset >= 60 ? `${preset / 60} 分钟` : `${preset} 秒`}
              </button>
            ))}
          </div>
          <button type="button" className="btn btn--primary" onClick={() => void saveInterval()} disabled={busy}>
            保存间隔
          </button>
        </div>
        <p className="settings-footnote">保存后按新间隔自动刷新，也可以在总览页手动刷新。</p>
      </section>
    </div>
  );
}
