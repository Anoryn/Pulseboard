import { useState } from 'react';
import packageJson from '../../package.json';
import {
  checkUpdate,
  errorMessage,
  INTERVAL_ERROR,
  INTERVAL_WARNING,
  pickProjectFolder,
  validRefreshInterval,
  type AppConfig,
  type DashboardData,
  type UpdateInfo,
} from '../lib/api';
import { formatInterval, normalizeInputPath } from '../lib/format';
import {
  IconAlert,
  IconChevronDown,
  IconClock,
  IconExternal,
  IconFolder,
  IconFolderOpen,
  IconCheck,
  IconPlus,
  IconRefresh,
  IconSliders,
  IconTrash,
  IconWarning,
} from '../lib/icons';

interface RootSettingsProps {
  data: DashboardData;
  warnings: string[];
  onSaveConfig: (config: AppConfig, notice: string, rescan?: boolean) => Promise<void>;
  onReveal: (path: string) => void;
}

const INTERVAL_PRESETS = [0, 60, 300, 900, 1800];
type Section = 'roots' | 'ignore' | 'interval' | 'update';

function isWindowsAbsolutePath(path: string): boolean {
  return /^[A-Za-z]:\\/.test(path) || /^\\\\[^\\]+\\[^\\]+/.test(path);
}

export function RootSettings({ data, warnings, onSaveConfig, onReveal }: RootSettingsProps) {
  const { config } = data;

  const { roots, ignore: { names, paths } } = config;
  const [intervalDraft, setIntervalDraft] = useState<string | null>(null);
  const interval = intervalDraft ?? String(config.refresh_interval_sec);
  const intervalChanged = interval !== String(config.refresh_interval_sec) || warnings.includes(INTERVAL_WARNING);

  const [rootInput, setRootInput] = useState('');
  const [nameInput, setNameInput] = useState('');
  const [pathInput, setPathInput] = useState('');
  const [error, setError] = useState<{ section: Section; message: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [updateBusy, setUpdateBusy] = useState(false);

  const editInterval = (value: string) => {
    setIntervalDraft(value === String(config.refresh_interval_sec) ? null : value);
    setError(null);
  };

  const showError = (section: Section, message: string) => setError({ section, message });
  const renderError = (section: Section) => error?.section === section && (
    <div className="inline-error" role="alert">
      <IconAlert size={15} /> <span>{error.message}</span>
    </div>
  );

  const persist = async (section: Section, next: AppConfig, notice: string): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      await onSaveConfig(next, notice, section !== 'interval');
      return true;
    } catch (err) {
      showError(section, errorMessage(err, '保存配置失败'));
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
      showError('roots', errorMessage(err, '无法选择目录'));
    } finally {
      setBusy(false);
    }
  };

  const addRoot = async () => {
    const cleaned = normalizeInputPath(rootInput);
    if (!cleaned || !isWindowsAbsolutePath(cleaned)) {
      showError('roots', '请输入有效的 Windows 根目录绝对路径，例如 D:\\Projects');
      return;
    }
    if (roots.some((item) => normalizeInputPath(item).toLowerCase() === cleaned.toLowerCase())) {
      showError('roots', '该根目录已存在，请勿重复添加');
      return;
    }
    const ok = await persist(
      'roots',
      { ...config, roots: [...roots, cleaned] },
      '根目录已添加并保存',
    );
    if (ok) setRootInput('');
  };

  const removeRoot = async (target: string) => {
    await persist(
      'roots',
      { ...config, roots: roots.filter((item) => item !== target) },
      '根目录已移除并保存',
    );
  };

  const addIgnoreName = async () => {
    const cleaned = nameInput.trim();
    if (!cleaned) {
      showError('ignore', '请输入要忽略的目录或文件名');
      return;
    }
    if (/[\\/:*?"<>|]/.test(cleaned)) {
      showError('ignore', '请填写完整的目录名或文件名。路径请填入「忽略绝对路径」，不支持通配符。');
      return;
    }
    if (names.some((item) => item.toLowerCase() === cleaned.toLowerCase())) {
      showError('ignore', '该忽略名称已存在');
      return;
    }
    const ok = await persist(
      'ignore',
      { ...config, ignore: { ...config.ignore, names: [...names, cleaned] } },
      '忽略名称已保存',
    );
    if (ok) setNameInput('');
  };

  const removeIgnoreName = async (target: string) => {
    await persist(
      'ignore',
      { ...config, ignore: { ...config.ignore, names: names.filter((item) => item !== target) } },
      '忽略名称已移除并保存',
    );
  };

  const addIgnorePath = async () => {
    const cleaned = normalizeInputPath(pathInput);
    if (!cleaned || !isWindowsAbsolutePath(cleaned)) {
      showError('ignore', '请输入要忽略的 Windows 绝对路径，例如 D:\\Projects\\Temp');
      return;
    }
    if (paths.some((item) => normalizeInputPath(item).toLowerCase() === cleaned.toLowerCase())) {
      showError('ignore', '该忽略路径已存在');
      return;
    }
    const ok = await persist(
      'ignore',
      { ...config, ignore: { ...config.ignore, paths: [...paths, cleaned] } },
      '忽略路径已保存',
    );
    if (ok) setPathInput('');
  };

  const removeIgnorePath = async (target: string) => {
    await persist(
      'ignore',
      { ...config, ignore: { ...config.ignore, paths: paths.filter((item) => item !== target) } },
      '忽略路径已移除并保存',
    );
  };

  const saveInterval = async () => {
    if (!intervalChanged) return;
    const parsed = Number(interval);
    if (!interval.trim() || !validRefreshInterval(parsed)) {
      showError('interval', INTERVAL_ERROR);
      return;
    }
    const ok = await persist('interval', { ...config, refresh_interval_sec: parsed }, '刷新间隔已保存');
    if (ok) setIntervalDraft(null);
  };

  const checkUpdates = async () => {
    setUpdateBusy(true);
    setError(null);
    try {
      setUpdate(await checkUpdate(true));
    } catch (err) {
      showError('update', errorMessage(err, '检查更新失败，请稍后重试。'));
    } finally {
      setUpdateBusy(false);
    }
  };

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">根目录与忽略</h1>
          <p className="page-subtitle">选择要扫描的目录，按需排除文件或调整刷新间隔。</p>
        </div>
        <button className="btn btn--secondary btn--sm" type="button" onClick={() => onReveal(data.cache_dir)}>
          <IconFolderOpen size={15} /> 打开数据目录
        </button>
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
              disabled={busy}
              onChange={(event) => { setRootInput(event.target.value); setError(null); }}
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
          <button type="button" className="btn btn--primary" onClick={() => void addRoot()} disabled={busy || !rootInput.trim()}>
            <IconPlus size={15} /> 添加
          </button>
        </div>

        {renderError('roots')}
        {roots.length > 0 && (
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
        )}
      </section>

      <details className="settings-card settings-options">
        <summary>
          <IconSliders size={16} />
          <span className="settings-card__title">忽略规则</span>
          <span className="settings-options__value num">{names.length + paths.length} 条</span>
          <IconChevronDown size={16} />
        </summary>
        <p className="settings-card__desc">按名称或绝对路径跳过项目、目录和文件。Git 未提交数按整个仓库统计。</p>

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
                disabled={busy}
                onChange={(event) => { setNameInput(event.target.value); setError(null); }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !busy && !event.nativeEvent.isComposing) void addIgnoreName();
                }}
                placeholder="例如 sandbox"
              />
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => void addIgnoreName()}
                disabled={busy || !nameInput.trim()}
              >
                <IconPlus size={14} /> 添加
              </button>
            </div>
            {names.length > 0 && <div className="chip-list">
              {names.map((name) => (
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
              ))}
            </div>}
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
                disabled={busy}
                onChange={(event) => { setPathInput(event.target.value); setError(null); }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !busy && !event.nativeEvent.isComposing) void addIgnorePath();
                }}
                placeholder="例如 D:\Projects\Temp"
              />
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => void addIgnorePath()}
                disabled={busy || !pathInput.trim()}
              >
                <IconPlus size={14} /> 添加
              </button>
            </div>
            {paths.length > 0 && <div className="chip-list chip-list--column">
              {paths.map((path) => (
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
              ))}
            </div>}
          </div>
        </div>
        {renderError('ignore')}
      </details>

      <details className="settings-card settings-options">
        <summary>
          <IconClock size={16} />
          <span className="settings-card__title">定时刷新间隔</span>
          <span className="settings-options__value num">
            {intervalChanged && '未保存 · '}{config.refresh_interval_sec ? formatInterval(config.refresh_interval_sec) : '定时刷新已关闭'}
          </span>
          <IconChevronDown size={16} />
        </summary>
        <p className="settings-card__desc">关闭定时刷新后，启动应用、修改根目录或忽略规则时仍会刷新。</p>
        <div className="input-row">
          <div className="number-input-wrap">
            <input
              className="text-input num"
              type="number"
              min={0}
              max={86400}
              value={interval}
              disabled={busy}
              onChange={(event) => editInterval(event.target.value)}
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
                className="preset-chip num"
                disabled={busy}
                aria-pressed={interval === String(preset)}
                onClick={() => editInterval(String(preset))}
              >
                {preset ? `${preset / 60} 分钟` : '关闭定时'}
              </button>
            ))}
          </div>
          <button type="button" className="btn btn--primary" onClick={() => void saveInterval()} disabled={busy || !intervalChanged}>
            保存间隔
          </button>
        </div>
        {renderError('interval')}
      </details>

      <section className="settings-card">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">版本与更新</h2>
            <p className="settings-card__desc">
              当前版本 v{packageJson.version}。仅检查 GitHub 正式版本，不会自动下载或安装。
            </p>
          </div>
          <button
            type="button"
            className="btn btn--secondary"
            onClick={() => void checkUpdates()}
            disabled={updateBusy}
          >
            <IconRefresh size={15} /> {updateBusy ? '检查中…' : '检查更新'}
          </button>
        </div>
        {update && (
          <div className="settings-update" role="status">
            {update.update_available ? (
              <>
                <strong>发现新版本 v{update.latest_version}</strong>
                <p>
                  当前版本 v{update.current_version} · 发布地址：
                  <span className="settings-update__url">{update.release_url}</span>
                </p>
              </>
            ) : (
              <p><IconCheck size={15} /> 当前已是最新版本（v{update.latest_version}）。</p>
            )}
          </div>
        )}
        {renderError('update')}
      </section>
    </div>
  );
}
