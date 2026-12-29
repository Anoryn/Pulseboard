import { Activity, lazy, memo, Suspense, useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type { UnlistenFn } from '@tauri-apps/api/event';
import {
  errorMessage,
  getDashboard,
  INTERVAL_WARNING,
  onScanProgress,
  openTodo,
  pickProjectFolder,
  revealInExplorer,
  saveNote,
  scanProjects,
  updateAiConfig,
  updateConfig,
  updateRules,
  validRefreshInterval,
  type AiConfig,
  type AppConfig,
  type DashboardData,
  type DashboardProject,
  type RuleConfig,
  type ScanProgress,
} from './lib/api';
import { IconAlert, IconCheck, IconRefresh, PulseMark } from './lib/icons';
import { Sidebar, type NavKey } from './components/Sidebar';
import { WarningBanner } from './components/WarningBanner';
import { Dashboard } from './dashboard/Dashboard';

const RootSettings = lazy(() =>
  import('./settings/RootSettings').then((mod) => ({ default: mod.RootSettings })),
);
const RulesSettings = lazy(() =>
  import('./settings/RulesSettings').then((mod) => ({ default: mod.RulesSettings })),
);
const AiSettings = lazy(() =>
  import('./settings/AiSettings').then((mod) => ({ default: mod.AiSettings })),
);
const DetailDrawer = lazy(() =>
  import('./details/DetailDrawer').then((mod) => ({ default: memo(mod.DetailDrawer) })),
);

const MemoDashboard = memo(Dashboard);
const MemoSidebar = memo(Sidebar);
const MemoWarningBanner = memo(WarningBanner);

const EMPTY_WARNINGS: string[] = [];

// Load each page on first use. Hide it without losing drafts or keeping its effects running.
function WorkspacePage({ active, children }: { active: boolean; children: ReactNode }) {
  const [visited, setVisited] = useState(active);
  useEffect(() => {
    if (active) setVisited(true);
  }, [active]);
  if (!active && !visited) return null;
  return (
    <Activity mode={active ? 'visible' : 'hidden'}>
      <Suspense fallback={<div className="spinner" />}>{children}</Suspense>
    </Activity>
  );
}

type ToastKind = 'success' | 'error';
interface ToastState {
  message: string;
  kind: ToastKind;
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
  const [dismissedWarnings, setDismissedWarnings] = useState('');
  const [toast, setToast] = useState<ToastState | null>(null);

  const opener = useRef<HTMLElement | null>(null);
  const scanningRef = useRef(false);
  const projectsVersionRef = useRef(0);
  const rescanRef = useRef(false);
  const savedVersionRef = useRef(0);
  const notesVersionRef = useRef(0);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback(
    (message: string, kind: ToastKind = 'success') => {
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
      setToast({ message, kind });
      toastTimerRef.current = window.setTimeout(() => setToast(null), 6000);
    },
    [],
  );

  const runScan = useCallback(async (full: boolean) => {
    if (scanningRef.current) return;
    scanningRef.current = true;
    projectsVersionRef.current += 1;
    setScanning(true);
    setProgress(null);
    setError(null);
    try {
      const version = savedVersionRef.current;
      const notesVersion = notesVersionRef.current;
      const next = await scanProjects(full);
      if (rescanRef.current) return;
      const settingsChanged = savedVersionRef.current !== version;
      const notesChanged = notesVersionRef.current !== notesVersion;
      setData((prev) => {
        // Keep edits committed while the scan was in flight.
        if (prev && settingsChanged) {
          const warnings = next.warnings.filter((warning) => warning !== INTERVAL_WARNING);
          if (prev.warnings.includes(INTERVAL_WARNING)) warnings.push(INTERVAL_WARNING);
          return { ...next, config: prev.config, rules: prev.rules, warnings };
        }
        if (prev && notesChanged) {
          return { ...next, config: { ...next.config, notes: prev.config.notes } };
        }
        return next;
      });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      scanningRef.current = false;
      if (rescanRef.current) {
        rescanRef.current = false;
        void runScan(false);
      } else {
        setScanning(false);
        setProgress(null);
      }
    }
  }, []);

  const runReveal = useCallback(
    async (path: string) => {
      try {
        await revealInExplorer(path);
      } catch (err) {
        showToast(errorMessage(err), 'error');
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
        if (snapshot.config.roots.length > 0) void runScan(false);
      } catch (err) {
        if (!cancelled) setError(errorMessage(err));
      } finally {
        if (!cancelled) setLoading(false);
      }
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
  const hasRoots = Boolean(data?.config.roots.length);

  // 按配置间隔执行定时增量刷新
  useEffect(() => {
    if (!autoRefresh || !hasRoots || !validRefreshInterval(intervalSec) || intervalSec === 0) return;
    const timer = window.setInterval(
      () => {
        void runScan(false);
      },
      intervalSec * 1000,
    );
    return () => window.clearInterval(timer);
  }, [autoRefresh, hasRoots, intervalSec, runScan]);

  useEffect(
    () => () => {
      if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    },
    [],
  );

  // Coalesce changes made during a scan. A refresh timer never queues extra work.
  const refreshAfterSave = useCallback(() => {
    if (scanningRef.current) rescanRef.current = true;
    else void runScan(false);
  }, [runScan]);

  // Reapply current rules to the SQLite snapshot while preserving scan warnings
  // and timing. A later scan or rule change takes precedence.
  const reassessProjects = useCallback(async () => {
    if (!hasRoots) return;
    if (scanningRef.current) {
      refreshAfterSave();
      return;
    }
    const version = ++projectsVersionRef.current;
    try {
      const { projects } = await getDashboard();
      if (projectsVersionRef.current === version) {
        setData((prev) => prev ? { ...prev, projects } : prev);
      }
    } catch {
      if (projectsVersionRef.current === version) refreshAfterSave();
    }
  }, [hasRoots, refreshAfterSave]);

  const handleSaveConfig = useCallback(
    async (config: AppConfig, notice: string, rescan = true) => {
      const notesVersion = notesVersionRef.current;
      const version = savedVersionRef.current;
      const saved = await updateConfig(config, data?.config);
      const notesChanged = notesVersionRef.current !== notesVersion;
      const settingsChanged = savedVersionRef.current !== version;
      savedVersionRef.current += 1;
      if (saved.refresh_interval_sec !== intervalSec) setAutoRefresh(true);
      setData((prev) => {
        if (!prev) return prev;
        const next = {
          ...saved,
          notes: notesChanged ? prev.config.notes : saved.notes,
          rules: settingsChanged ? prev.rules : saved.rules,
          ai: settingsChanged ? prev.config.ai : saved.ai,
        };
        return {
          ...prev, config: next, rules: next.rules,
          warnings: prev.warnings.filter((warning) => warning !== INTERVAL_WARNING),
        };
      });
      showToast(notice);
      if (rescan) {
        refreshAfterSave();
      } else if ((Object.keys(saved.rules) as Array<keyof RuleConfig>).some(
        (key) => saved.rules[key] !== config.rules[key],
      )) {
        // Saving the interval also reads any edits made directly in rules.json.
        await reassessProjects();
      }
    },
    [data?.config, intervalSec, reassessProjects, refreshAfterSave, showToast],
  );

  const handleSaveRules = useCallback(
    async (rules: RuleConfig) => {
      const saved = await updateRules(rules);
      savedVersionRef.current += 1;
      setData((prev) =>
        prev ? { ...prev, rules: saved, config: { ...prev.config, rules: saved } } : prev,
      );
      showToast('规则已保存');
      await reassessProjects();
    },
    [reassessProjects, showToast],
  );

  const handleSaveAiConfig = useCallback(async (ai: AiConfig) => {
    const saved = await updateAiConfig(ai);
    savedVersionRef.current += 1;
    setData((prev) => (prev ? { ...prev, config: { ...prev.config, ai: saved } } : prev));
    return saved;
  }, []);

  const handleSaveNote = useCallback(async (projectId: string, content: string) => {
    await saveNote(projectId, content);
    notesVersionRef.current += 1;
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
        showToast(errorMessage(err), 'error');
      }
    },
    [showToast],
  );

  const handleOpenProject = useCallback((item: DashboardProject) => {
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setSelectedId(item.project.id);
  }, []);

  const handleCloseDrawer = useCallback(() => {
    setSelectedId(null);
    requestAnimationFrame(() => opener.current?.focus({ preventScroll: true }));
  }, []);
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
  const handleNavigateAi = useCallback(() => {
    setSelectedId(null);
    setActiveNav('ai');
  }, []);
  const addFirstRoot = useCallback(async () => {
    if (!data || data.config.roots.length) return;
    try {
      const folder = await pickProjectFolder();
      if (folder) await handleSaveConfig({ ...data.config, roots: [folder] }, '已添加项目根目录');
    } catch (err) {
      showToast(errorMessage(err), 'error');
    }
  }, [data, handleSaveConfig, showToast]);

  useEffect(() => {
    window.scrollTo(0, 0);
  }, [activeNav]);

  // 项目被移除时清理选中态，避免重新出现后抽屉自动弹出
  useEffect(() => {
    if (selectedId && data && !data.projects.some((item) => item.project.id === selectedId)) {
      setSelectedId(null);
    }
  }, [data, selectedId]);

  const warnings = data?.warnings ?? EMPTY_WARNINGS;
  const warningKey = JSON.stringify(warnings);
  const handleDismissBanner = useCallback(() => setDismissedWarnings(warningKey), [warningKey]);
  useEffect(() => {
    if (!warnings.length) setDismissedWarnings('');
  }, [warnings.length]);
  const selectedProject =
    selectedId ? data?.projects.find((item) => item.project.id === selectedId) ?? null : null;

  if (loading) {
    return (
      <div className="boot-screen">
        <PulseMark size={44} />
        <h1>Pulseboard</h1>
        <p>正在加载项目…</p>
        <span className="spinner" />
      </div>
    );
  }

  if (!data) {
    return (
      <div className="boot-screen">
        <PulseMark size={44} />
        <h1>无法载入仪表盘数据</h1>
        <p className="boot-screen__error">{error ?? '暂时无法读取项目，请重新加载。'}</p>
        <button
          type="button"
          className="btn btn--primary"
          onClick={() => {
            setLoading(true);
            void getDashboard()
              .then((snapshot) => {
                setData(snapshot);
                setError(null);
                if (snapshot.config.roots.length) void runScan(false);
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
      <div inert={!!selectedProject}>
        <MemoSidebar
          active={activeNav}
          onNavigate={setActiveNav}
          warnings={warnings}
        />

        <main className="main-area">
          {activeNav !== 'roots' && warnings.length > 0 && warningKey !== dismissedWarnings ? (
            <MemoWarningBanner warnings={warnings} onDismiss={handleDismissBanner} />
          ) : null}

          {error ? (
            <div className="inline-error inline-error--page" role="alert">
              <IconAlert size={16} />
              <span>{error}</span>
              <button type="button" className="btn btn--secondary btn--sm" onClick={handleRefresh}>
                重试
              </button>
            </div>
          ) : null}

          <WorkspacePage active={activeNav === 'overview'}>
            <MemoDashboard
              data={data}
              scanning={scanning}
              progress={progress}
              autoRefresh={autoRefresh}
              onToggleAutoRefresh={handleToggleAutoRefresh}
              onRefresh={handleRefresh}
              onNavigate={setActiveNav}
              onAddRoot={addFirstRoot}
              onOpenProject={handleOpenProject}
              onReveal={handleReveal}
            />
          </WorkspacePage>
          <WorkspacePage active={activeNav === 'roots'}>
            <RootSettings
              data={data}
              warnings={warnings}
              onSaveConfig={handleSaveConfig}
              onReveal={handleReveal}
            />
          </WorkspacePage>
          <WorkspacePage active={activeNav === 'rules'}>
            <RulesSettings rules={data.rules} onSaveRules={handleSaveRules} />
          </WorkspacePage>
          <WorkspacePage active={activeNav === 'ai'}>
            <AiSettings config={data.config.ai} onSaveAiConfig={handleSaveAiConfig} onToast={showToast} />
          </WorkspacePage>
        </main>
      </div>

      {selectedProject && <Suspense fallback={null}>
        <DetailDrawer
          key={selectedProject.project.id}
          aiEnabled={data.config.ai.enabled}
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
      </Suspense>}

      {toast ? (
        <div className={`toast toast--${toast.kind}`} role="status">
          {toast.kind === 'success' ? <IconCheck size={15} /> : <IconAlert size={15} />}
          <span>{toast.message}</span>
        </div>
      ) : null}
    </div>
  );
}
