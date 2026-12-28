import { lazy, memo, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import {
  getDashboard,
  onScanProgress,
  openTodo,
  revealInExplorer,
  saveNote,
  scanProjects,
  updateAiConfig,
  updateConfig,
  updateRules,
  type AiConfig,
  type AppConfig,
  type DashboardData,
  type DashboardProject,
  type RuleConfig,
  type ScanProgress,
} from './lib/api';
import { IconAlert, IconArrowRight, IconCheck, IconRefresh, PulseMark } from './lib/icons';
import { Dashboard } from './components/Dashboard';
import { Sidebar, type NavKey } from './components/Sidebar';
import { WarningBanner } from './components/WarningBanner';

const Settings = lazy(() =>
  import('./components/Settings').then((mod) => ({ default: mod.Settings })),
);
const RulesSettings = lazy(() =>
  import('./components/RulesSettings').then((mod) => ({ default: mod.RulesSettings })),
);
const AiSettings = lazy(() =>
  import('./components/AiSettings').then((mod) => ({ default: mod.AiSettings })),
);
const DetailDrawer = lazy(() =>
  import('./components/DetailDrawer').then((mod) => ({ default: memo(mod.DetailDrawer) })),
);

const MemoDashboard = memo(Dashboard);
const MemoSidebar = memo(Sidebar);
const MemoWarningBanner = memo(WarningBanner);

const EMPTY_WARNINGS: string[] = [];

type ToastKind = 'success' | 'error';
interface ToastState {
  message: string;
  kind: ToastKind;
  action?: { label: string; onClick: () => void };
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : '操作失败，请稍后重试';
}

export default function App() {
  const [data, setData] = useState<DashboardData | null>(null);
  const [loading, setLoading] = useState(true);
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [activeNav, setActiveNav] = useState<NavKey>('overview');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [toast, setToast] = useState<ToastState | null>(null);

  const scanningRef = useRef(false);
  const savedVersionRef = useRef(0);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback(
    (message: string, kind: ToastKind = 'success', action?: ToastState['action']) => {
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
      setToast({ message, kind, action });
      toastTimerRef.current = window.setTimeout(() => setToast(null), 6000);
    },
    [],
  );

  const runScan = useCallback(async (full: boolean) => {
    if (scanningRef.current) return;
    scanningRef.current = true;
    setScanning(true);
    setProgress(null);
    setError(null);
    try {
      const version = savedVersionRef.current;
      const next = await scanProjects(full);
      setData((prev) => {
        // 扫描期间若保存了配置/规则/备注，勿用扫描启动时读取的旧配置覆盖
        if (prev && savedVersionRef.current !== version) {
          return { ...next, config: prev.config, rules: prev.rules };
        }
        return next;
      });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      scanningRef.current = false;
      setScanning(false);
      setProgress(null);
    }
  }, []);

  const runReveal = useCallback(
    async (path: string) => {
      try {
        await revealInExplorer(path);
      } catch (err) {
        showToast(`无法在资源管理器中打开：${errorMessage(err)}`, 'error');
      }
    },
    [showToast],
  );

  // 启动时加载已有快照，随后自动执行一次增量扫描
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const snapshot = await getDashboard();
        if (cancelled) return;
        setData(snapshot);
        setError(null);
      } catch (err) {
        if (!cancelled) setError(errorMessage(err));
      } finally {
        if (!cancelled) setLoading(false);
      }
      if (!cancelled) await runScan(false);
    })();
    return () => {
      cancelled = true;
    };
  }, [runScan]);

  // 订阅扫描进度事件，卸载时确保解绑
  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | null = null;
    void onScanProgress((payload) => {
      if (!disposed) setProgress(payload);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // 事件订阅失败不影响主流程
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const intervalSec = data?.config.refresh_interval_sec ?? 300;
  const hasData = data !== null;

  // 按配置间隔执行定时增量刷新
  useEffect(() => {
    if (!autoRefresh || !hasData || intervalSec <= 0) return;
    const timer = window.setInterval(
      () => {
        void runScan(false);
      },
      Math.max(10, intervalSec) * 1000,
    );
    return () => window.clearInterval(timer);
  }, [autoRefresh, hasData, intervalSec, runScan]);

  useEffect(
    () => () => {
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    },
    [],
  );

  const handleSaveConfig = useCallback(
    async (config: AppConfig, notice: string) => {
      const saved = await updateConfig(config);
      savedVersionRef.current += 1;
      setData((prev) => (prev ? { ...prev, config: saved, rules: saved.rules } : prev));
      showToast(notice, 'success', { label: '立即扫描', onClick: () => void runScan(false) });
    },
    [runScan, showToast],
  );

  const handleSaveRules = useCallback(
    async (rules: RuleConfig) => {
      const saved = await updateRules(rules);
      savedVersionRef.current += 1;
      setData((prev) =>
        prev ? { ...prev, rules: saved, config: { ...prev.config, rules: saved } } : prev,
      );
      showToast('规则已保存，可立即刷新重新评估项目', 'success', {
        label: '立即扫描',
        onClick: () => void runScan(false),
      });
    },
    [runScan, showToast],
  );

  const handleSaveAiConfig = useCallback(async (ai: AiConfig) => {
    const saved = await updateAiConfig(ai);
    savedVersionRef.current += 1;
    setData((prev) => (prev ? { ...prev, config: { ...prev.config, ai: saved } } : prev));
    return saved;
  }, []);

  const handleSaveNote = useCallback(async (projectId: string, content: string) => {
    await saveNote(projectId, content);
    savedVersionRef.current += 1;
    setData((prev) => {
      if (!prev) return prev;
      const notes = { ...prev.config.notes };
      if (content) notes[projectId] = content;
      else delete notes[projectId];
      return { ...prev, config: { ...prev.config, notes } };
    });
  }, []);

  const handleOpenTodo = useCallback(
    async (projectPath: string, file: string, line: number) => {
      try {
        await openTodo(projectPath, file, line);
      } catch (err) {
        showToast(`无法打开 TODO 位置：${errorMessage(err)}`, 'error');
      }
    },
    [showToast],
  );

  const handleOpenProject = useCallback((item: DashboardProject) => {
    setSelectedId(item.project.id);
  }, []);

  const handleCloseDrawer = useCallback(() => setSelectedId(null), []);
  const handleToggleAutoRefresh = useCallback(() => setAutoRefresh((prev) => !prev), []);
  const handleRefresh = useCallback(() => {
    void runScan(false);
  }, [runScan]);
  const handleReveal = useCallback(
    (path: string) => {
      void runReveal(path);
    },
    [runReveal],
  );
  const handleDismissBanner = useCallback(() => setBannerDismissed(true), []);
  const handleNavigateAi = useCallback(() => setActiveNav('ai'), []);

  // 项目被移除时清理选中态，避免重新出现后抽屉自动弹出
  useEffect(() => {
    if (selectedId && data && !data.projects.some((item) => item.project.id === selectedId)) {
      setSelectedId(null);
    }
  }, [data, selectedId]);

  const warnings = data?.warnings ?? EMPTY_WARNINGS;
  const selectedProject =
    data?.projects.find((item) => item.project.id === selectedId) ?? null;

  if (loading) {
    return (
      <div className="boot-screen">
        <PulseMark size={44} />
        <h1>Pulseboard</h1>
        <p>正在加载本地项目快照…</p>
        <span className="spinner" />
      </div>
    );
  }

  if (!data) {
    return (
      <div className="boot-screen">
        <PulseMark size={44} />
        <h1>无法载入仪表盘数据</h1>
        <p className="boot-screen__error">{error ?? '未收到后端返回的数据'}</p>
        <button
          type="button"
          className="btn btn--primary"
          onClick={() => {
            setLoading(true);
            void getDashboard()
              .then((snapshot) => {
                setData(snapshot);
                setError(null);
              })
              .catch((err) => setError(errorMessage(err)))
              .finally(() => setLoading(false));
          }}
        >
          <IconRefresh size={15} /> 重新加载
        </button>
      </div>
    );
  }

  return (
    <div className="app-shell">
      <MemoSidebar
        active={activeNav}
        onNavigate={setActiveNav}
        cacheDir={data.cache_dir}
        warnings={warnings}
      />

      <main className="main-area">
        {warnings.length > 0 && !bannerDismissed ? (
          <MemoWarningBanner warnings={warnings} onDismiss={handleDismissBanner} />
        ) : null}

        {error ? (
          <div className="inline-error inline-error--page" role="alert">
            <IconAlert size={16} />
            <span>扫描失败：{error}</span>
            <button type="button" className="btn btn--secondary btn--sm" onClick={handleRefresh}>
              重试
            </button>
          </div>
        ) : null}

        <Suspense fallback={<div className="spinner" />}>
          {activeNav === 'overview' ? (
            <MemoDashboard
              data={data}
              scanning={scanning}
              progress={progress}
              autoRefresh={autoRefresh}
              onToggleAutoRefresh={handleToggleAutoRefresh}
              onRefresh={handleRefresh}
              onNavigate={setActiveNav}
              onOpenProject={handleOpenProject}
              onReveal={handleReveal}
            />
          ) : activeNav === 'roots' ? (
            <Settings
              data={data}
              warnings={warnings}
              onSaveConfig={handleSaveConfig}
              onReveal={handleReveal}
            />
          ) : activeNav === 'rules' ? (
            <RulesSettings rules={data.rules} onSaveRules={handleSaveRules} />
          ) : (
            <AiSettings onSaveAiConfig={handleSaveAiConfig} onToast={showToast} />
          )}
        </Suspense>
      </main>

      <Suspense fallback={null}>
        <DetailDrawer
          key={selectedId ?? 'closed'}
          item={selectedProject}
          rules={data.rules}
          note={selectedId ? (data.config.notes[selectedId] ?? '') : ''}
          onClose={handleCloseDrawer}
          onReveal={handleReveal}
          onSaveNote={handleSaveNote}
          onOpenTodo={handleOpenTodo}
          onNavigateAi={handleNavigateAi}
          onToast={showToast}
        />
      </Suspense>

      {toast ? (
        <div className={`toast toast--${toast.kind}`} role="status">
          {toast.kind === 'success' ? <IconCheck size={15} /> : <IconAlert size={15} />}
          <span>{toast.message}</span>
          {toast.action ? (
            <button type="button" className="toast__action" onClick={toast.action.onClick}>
              {toast.action.label} <IconArrowRight size={13} />
            </button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
