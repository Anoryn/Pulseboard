import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import type {
  DashboardData,
  DashboardProject,
  ProjectStatus,
  ScanProgress as ScanProgressPayload,
} from '../lib/api';
import {
  formatDuration,
  formatExactTime,
  formatInterval,
  formatNumber,
  formatRelativeTime,
} from '../lib/format';
import {
  IconAlert,
  IconArrowRight,
  IconCards,
  IconCheck,
  IconClock,
  IconList,
  IconRefresh,
  IconSearch,
  IconFolderOpen,
  IconBox,
  FolderArt,
  IconX,
} from '../lib/icons';
import { STATUS_META } from '../lib/status';
import type { NavKey } from './Sidebar';
import { ProjectCard } from './ProjectCard';
import { ProjectList } from './ProjectList';
import { ScanProgress } from './ScanProgress';

type StatusFilter = ProjectStatus | 'all';
type SortKey = 'priority' | 'modified' | 'todos' | 'dirty';
type ViewMode = 'card' | 'list';
const PAGE_SIZE = 60;

interface DashboardProps {
  data: DashboardData;
  scanning: boolean;
  progress: ScanProgressPayload | null;
  autoRefresh: boolean;
  onToggleAutoRefresh: () => void;
  onRefresh: () => void;
  onAddRoot: () => Promise<void>;
  onNavigate: (key: NavKey) => void;
  onOpenProject: (item: DashboardProject) => void;
  onReveal: (path: string) => void;
}

export function Dashboard({
  data,
  scanning,
  progress,
  autoRefresh,
  onToggleAutoRefresh,
  onRefresh,
  onAddRoot,
  onNavigate,
  onOpenProject,
  onReveal,
}: DashboardProps) {
  const [query, setQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [sortBy, setSortBy] = useState<SortKey>('priority');
  const [view, setView] = useState<ViewMode>('card');
  const [picking, setPicking] = useState(false);
  const [limit, setLimit] = useState(PAGE_SIZE);
  const keyword = useDeferredValue(query.trim().toLowerCase());
  const search = useRef<HTMLInputElement>(null);
  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      if (event.isComposing || event.altKey || document.querySelector('[role="dialog"]')) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k' && search.current) {
        event.preventDefault();
        search.current.focus();
        search.current.select();
      }
    }
    window.addEventListener('keydown', focusSearch);
    return () => window.removeEventListener('keydown', focusSearch);
  }, []);

  const counts = useMemo(() => {
    const result: Record<ProjectStatus, number> = { attention: 0, active: 0, stalled: 0 };
    for (const item of data.projects) {
      if (item.assessment.status in result) {
        result[item.assessment.status] += 1;
      }
    }
    return result;
  }, [data.projects]);

  // 预计算小写搜索索引，避免每次输入都为每个项目重建数组/字符串
  const searchIndex = useMemo(() => {
    const index = new Map<string, string>();
    for (const { project } of data.projects) {
      index.set(
        project.id,
        [
          project.name,
          project.path,
          ...project.structure.languages,
          ...project.structure.tech_stack,
        ]
          .join(' ')
          .toLowerCase(),
      );
    }
    return index;
  }, [data.projects]);

  const visibleProjects = useMemo(() => {
    if (!keyword && statusFilter === 'all' && sortBy === 'priority') return data.projects;
    const filtered = data.projects.filter(({ project, assessment }) => {
      if (statusFilter !== 'all' && assessment.status !== statusFilter) return false;
      if (!keyword) return true;
      return (searchIndex.get(project.id) ?? '').includes(keyword);
    });

    switch (sortBy) {
      case 'modified':
        filtered.sort((a, b) => (b.project.last_modified ?? 0) - (a.project.last_modified ?? 0));
        break;
      case 'todos':
        filtered.sort((a, b) => b.project.todo_count - a.project.todo_count);
        break;
      case 'dirty':
        filtered.sort((a, b) => b.project.git.dirty_files - a.project.git.dirty_files);
        break;
    }
    return filtered;
  }, [data.projects, searchIndex, keyword, statusFilter, sortBy]);

  const shown = useMemo(() => visibleProjects.slice(0, limit), [visibleProjects, limit]);

  const hasFilters = query.trim() !== '' || statusFilter !== 'all';
  const clearFilters = useCallback(() => {
    setQuery('');
    setLimit(PAGE_SIZE);
    setStatusFilter('all');
  }, []);
  const handleStatusFilter = useCallback((key: StatusFilter) => {
    setLimit(PAGE_SIZE);
    setStatusFilter((prev) => (prev === key && key !== 'all' ? 'all' : key));
  }, []);
  const handleQueryChange = useCallback((value: string) => {
    setQuery(value);
    setLimit(PAGE_SIZE);
  }, []);
  const handleSortChange = useCallback((value: SortKey) => setSortBy(value), []);
  const handleViewChange = useCallback((value: ViewMode) => setView(value), []);

  const rootsEmpty = data.config.roots.length === 0;
  const projectCount = data.projects.length;
  const staleDays = data.rules.stale_days;
  const rules = data.rules;

  // 进度事件只影响 ScanProgress，其余子树复用同一元素引用
  const content = useMemo(() => {
    const metricCards: Array<{
      key: StatusFilter;
      label: string;
      value: number;
      hint: string;
      icon: typeof IconAlert;
      className: string;
    }> = [
      {
        key: 'all',
        label: '全部项目',
        value: projectCount,
        hint: '显示所有项目',
        icon: IconBox,
        className: 'metric-tile--total',
      },
      {
        key: 'attention',
        label: STATUS_META.attention.label,
        value: counts.attention,
        hint: '查看有待处理事项的项目',
        icon: IconAlert,
        className: 'metric-tile--attention',
      },
      {
        key: 'active',
        label: STATUS_META.active.label,
        value: counts.active,
        hint: '查看近期有提交或改动的项目',
        icon: IconCheck,
        className: 'metric-tile--active',
      },
      {
        key: 'stalled',
        label: STATUS_META.stalled.label,
        value: counts.stalled,
        hint: `超过 ${staleDays} 天无活动`,
        icon: IconClock,
        className: 'metric-tile--stalled',
      },
    ];

    if (rootsEmpty) {
      return (
        <div className="empty-guide">
          <FolderArt />
          <h2>从一个项目目录开始</h2>
          <p>选择存放代码的文件夹，Pulseboard 会自动发现项目，<br />汇总 Git 改动、待办标记和最近活动。</p>
          <div className="empty-guide__actions">
            <button type="button" className="btn btn--primary" disabled={picking} onClick={async () => {
              setPicking(true);
              try { await onAddRoot(); } finally { setPicking(false); }
            }}>
              <IconFolderOpen size={17} /> {picking ? '正在选择…' : '选择项目目录'}
            </button>
            <button type="button" className="btn btn--secondary" onClick={() => onNavigate('roots')}>
              手动输入路径 <IconArrowRight size={15} />
            </button>
          </div>
          <small>只读扫描，项目文件保留在原处</small>
        </div>
      );
    }

    return (
      <>
        <div className="metric-grid" role="group" aria-label="按项目状态筛选">
          {metricCards.map(({ key, label, value, hint, icon: Icon, className }) => (
            <button
              key={key}
              type="button"
              className={`metric-tile ${className} ${
                statusFilter === key ? 'metric-tile--selected' : ''
              }`}
              onClick={() => handleStatusFilter(key)}
              title={hint}
              aria-pressed={statusFilter === key}
            >
              <span className="metric-tile__icon"><Icon size={18} /></span>
              <span className="metric-tile__label">{label}</span>
              <span className="metric-tile__value num">{formatNumber(value)}</span>
            </button>
          ))}
        </div>

        <div className="toolbar">
          <div className="toolbar__search">
            <IconSearch size={15} />
            <input
              type="text"
              ref={search}
              onKeyDown={(event) => {
                if (event.key === 'Escape' && !event.nativeEvent.isComposing) handleQueryChange('');
              }}
              value={query}
              onChange={(event) => handleQueryChange(event.target.value)}
              placeholder="搜索项目、路径、语言或技术栈"
              aria-label="搜索项目"
            />
            {query ? (
              <button type="button" className="icon-btn icon-btn--tiny" onClick={() => handleQueryChange('')} title="清除搜索">
                <IconX size={13} />
              </button>
            ) : <kbd>Ctrl K</kbd>}
          </div>

          <span className="toolbar__count num" role="status">
            {hasFilters ? '匹配 ' : '共 '}{formatNumber(visibleProjects.length)} 个项目
          </span>
          <div className="toolbar__right">
            <label className="select-wrap">
              <span className="sr-only">排序方式</span>
              <select value={sortBy} onChange={(event) => handleSortChange(event.target.value as SortKey)}>
                <option value="priority">默认优先级</option>
                <option value="modified">最近改动</option>
                <option value="todos">TODO 数</option>
                <option value="dirty">未提交数</option>
              </select>
            </label>
            <div className="view-toggle" role="group" aria-label="视图切换">
              <button
                type="button"
                className={view === 'card' ? 'view-toggle__btn view-toggle__btn--active' : 'view-toggle__btn'}
                onClick={() => handleViewChange('card')}
                title="卡片视图"
                aria-pressed={view === 'card'}
              >
                <IconCards size={15} />
              </button>
              <button
                type="button"
                className={view === 'list' ? 'view-toggle__btn view-toggle__btn--active' : 'view-toggle__btn'}
                onClick={() => handleViewChange('list')}
                title="列表视图"
                aria-pressed={view === 'list'}
              >
                <IconList size={15} />
              </button>
            </div>
          </div>
        </div>

        {visibleProjects.length === 0 ? (
          <div className="empty-filter">
            <div className="empty-filter__title">
              {hasFilters ? '没有匹配的项目' : '尚未发现项目'}
            </div>
            <p>
              {hasFilters
                ? '试试调整搜索关键词或状态筛选条件。'
                : '当前根目录下未识别到项目，可检查目录内容或调整忽略规则。'}
            </p>
            {hasFilters ? (
              <button type="button" className="btn btn--secondary" onClick={clearFilters}>
                清除筛选
              </button>
            ) : (
              <button
                type="button"
                className="btn btn--secondary"
                onClick={() => onNavigate('roots')}
              >
                检查根目录与忽略规则
              </button>
            )}
          </div>
        ) : view === 'card' ? (
          <div className="project-grid">
            {shown.map((item) => (
              <ProjectCard
                key={item.project.id}
                item={item}
                rules={rules}
                onOpen={onOpenProject}
                onReveal={onReveal}
              />
            ))}
          </div>
        ) : (
          <ProjectList
            items={shown}
            rules={rules}
            onOpen={onOpenProject}
            onReveal={onReveal}
          />
        )}
        {shown.length < visibleProjects.length && (
          <button className="btn btn--secondary show-more" type="button" onClick={() => setLimit((n) => n + PAGE_SIZE)}>
            查看更多 · 还有 {formatNumber(visibleProjects.length - shown.length)} 个项目
          </button>
        )}
      </>
    );
  }, [
    rootsEmpty,
    onAddRoot,
    picking,
    shown,
    counts,
    visibleProjects,
    statusFilter,
    query,
    sortBy,
    view,
    hasFilters,
    staleDays,
    projectCount,
    rules,
    clearFilters,
    handleStatusFilter,
    handleQueryChange,
    handleSortChange,
    handleViewChange,
    onNavigate,
    onOpenProject,
    onReveal,
  ]);

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">项目总览</h1>
          {!rootsEmpty && (scanning ? (
            <ScanProgress progress={progress} />
          ) : (
            <div className="scan-meta" title={formatExactTime(data.last_scan_at)}>
              <IconClock size={14} />
              {data.last_scan_at ? (
                <span>{data.incremental ? '增量' : '全量'}扫描 · {formatRelativeTime(data.last_scan_at)}</span>
              ) : <span>尚未扫描</span>}
              {data.scan_duration_ms > 0 && <span>· {formatDuration(data.scan_duration_ms)}</span>}
              <span>· {data.config.roots.length} 个根目录</span>
            </div>
          ))}
        </div>
        {!rootsEmpty && <div className="page-header__controls">
          <button
            type="button"
            role="switch"
            aria-checked={autoRefresh}
            className={`auto-refresh ${autoRefresh ? 'auto-refresh--on' : ''}`}
            onClick={onToggleAutoRefresh}
            title={`按配置间隔自动增量刷新（${formatInterval(data.config.refresh_interval_sec)}）`}
          >
            <span className="auto-refresh__track">
              <span className="auto-refresh__thumb" />
            </span>
            <span className="auto-refresh__label">
              自动刷新 <small className="num">{formatInterval(data.config.refresh_interval_sec)}</small>
            </span>
          </button>
          <button type="button" className="btn btn--primary refresh-btn" onClick={onRefresh} disabled={scanning}>
            <IconRefresh size={15} className={scanning ? 'spin' : undefined} />
            {scanning ? '扫描中…' : '刷新'}
          </button>
        </div>}
      </header>

      {content}
    </div>
  );
}
