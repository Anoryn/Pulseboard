import { useCallback, useMemo, useState } from 'react';
import type {
  DashboardData,
  DashboardProject,
  ProjectStatus,
  ScanProgress as ScanProgressPayload,
} from '../lib/api';
import {
  formatDuration,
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
  IconSpark,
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

interface DashboardProps {
  data: DashboardData;
  scanning: boolean;
  progress: ScanProgressPayload | null;
  autoRefresh: boolean;
  onToggleAutoRefresh: () => void;
  onRefresh: () => void;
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
  onNavigate,
  onOpenProject,
  onReveal,
}: DashboardProps) {
  const [query, setQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [sortBy, setSortBy] = useState<SortKey>('priority');
  const [view, setView] = useState<ViewMode>('card');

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
    const keyword = query.trim().toLowerCase();
    const filtered = data.projects.filter(({ project, assessment }) => {
      if (statusFilter !== 'all' && assessment.status !== statusFilter) return false;
      if (!keyword) return true;
      return (searchIndex.get(project.id) ?? '').includes(keyword);
    });

    if (sortBy === 'priority') return filtered;
    const sorted = [...filtered];
    switch (sortBy) {
      case 'modified':
        sorted.sort((a, b) => (b.project.last_modified ?? 0) - (a.project.last_modified ?? 0));
        break;
      case 'todos':
        sorted.sort((a, b) => b.project.todo_count - a.project.todo_count);
        break;
      case 'dirty':
        sorted.sort((a, b) => b.project.git.dirty_files - a.project.git.dirty_files);
        break;
    }
    return sorted;
  }, [data.projects, searchIndex, query, statusFilter, sortBy]);

  const hasFilters = query.trim() !== '' || statusFilter !== 'all';
  const clearFilters = useCallback(() => {
    setQuery('');
    setStatusFilter('all');
  }, []);
  const handleStatusFilter = useCallback((key: StatusFilter) => {
    setStatusFilter((prev) => (prev === key && key !== 'all' ? 'all' : key));
  }, []);
  const handleQueryChange = useCallback((value: string) => setQuery(value), []);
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
        label: '项目总数',
        value: projectCount,
        hint: '已自动发现的项目',
        icon: IconSpark,
        className: 'metric-tile--total',
      },
      {
        key: 'attention',
        label: STATUS_META.attention.label,
        value: counts.attention,
        hint: '存在待处理风险',
        icon: IconAlert,
        className: 'metric-tile--attention',
      },
      {
        key: 'active',
        label: STATUS_META.active.label,
        value: counts.active,
        hint: '近期有提交或改动',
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
          <div className="empty-guide__icon">
            <IconClock size={26} />
          </div>
          <h2>还没有配置项目根目录</h2>
          <p>添加一个或多个项目根目录开始自动采集，Pulseboard 会自动识别项目、Git 状态与待办标记。</p>
          <button type="button" className="btn btn--primary" onClick={() => onNavigate('roots')}>
            前往根目录设置 <IconArrowRight size={15} />
          </button>
        </div>
      );
    }

    return (
      <>
        <div className="metric-grid">
          {metricCards.map(({ key, label, value, hint, icon: Icon, className }) => (
            <button
              key={key}
              type="button"
              className={`metric-tile ${className} ${
                statusFilter === key && key !== 'all' ? 'metric-tile--selected' : ''
              }`}
              onClick={() => handleStatusFilter(key)}
              title={`点击筛选「${label}」`}
            >
              <div className="metric-tile__top">
                <span className="metric-tile__label">{label}</span>
                <span className="metric-tile__icon">
                  <Icon size={16} />
                </span>
              </div>
              <div className="metric-tile__value num">{formatNumber(value)}</div>
              <div className="metric-tile__hint">{hint}</div>
            </button>
          ))}
        </div>

        <div className="toolbar">
          <div className="toolbar__search">
            <IconSearch size={15} />
            <input
              type="text"
              value={query}
              onChange={(event) => handleQueryChange(event.target.value)}
              placeholder="搜索项目名称、路径、语言或技术栈…"
              aria-label="搜索项目"
            />
            {query ? (
              <button type="button" className="icon-btn icon-btn--tiny" onClick={() => handleQueryChange('')} title="清除搜索">
                <IconX size={13} />
              </button>
            ) : null}
          </div>

          <div className="toolbar__filters" role="group" aria-label="状态筛选">
            <button
              type="button"
              className={`filter-pill ${statusFilter === 'all' ? 'filter-pill--active' : ''}`}
              onClick={() => handleStatusFilter('all')}
            >
              全部 <span className="num">{projectCount}</span>
            </button>
            {(['attention', 'active', 'stalled'] as const).map((status) => (
              <button
                key={status}
                type="button"
                className={`filter-pill filter-pill--${status} ${
                  statusFilter === status ? 'filter-pill--active' : ''
                }`}
                onClick={() => handleStatusFilter(status)}
              >
                <span className="filter-pill__dot" />
                {STATUS_META[status].label} <span className="num">{counts[status]}</span>
              </button>
            ))}
          </div>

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
            {visibleProjects.map((item) => (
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
            items={visibleProjects}
            rules={rules}
            onOpen={onOpenProject}
            onReveal={onReveal}
          />
        )}
      </>
    );
  }, [
    rootsEmpty,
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
          <h1 className="page-title">项目仪表盘</h1>
          <p className="page-subtitle">
            自动采集本地项目状态，无需手工录入 · 只读扫描，不修改你的项目文件
          </p>
        </div>
        <div className="page-header__controls">
          <div className="scan-meta" title={data.last_scan_at ? `上次扫描：${formatRelativeTime(data.last_scan_at)}` : '尚未扫描'}>
            <span>
              上次扫描 <strong className="num">{formatRelativeTime(data.last_scan_at)}</strong>
            </span>
            <span className="scan-meta__sep">·</span>
            <span>
              耗时 <strong className="num">{formatDuration(data.scan_duration_ms)}</strong>
            </span>
            <span className="scan-meta__sep">·</span>
            <span>{data.incremental ? '增量' : '全量'}</span>
          </div>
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
          <button type="button" className="btn btn--primary" onClick={onRefresh} disabled={scanning}>
            <IconRefresh size={15} className={scanning ? 'spin' : undefined} />
            {scanning ? '扫描中…' : '刷新'}
          </button>
        </div>
      </header>

      <ScanProgress scanning={scanning} progress={progress} />

      {content}
    </div>
  );
}
