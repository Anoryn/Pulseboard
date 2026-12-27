import { useEffect } from 'react';
import type { DashboardProject, RuleConfig } from '../lib/api';
import {
  formatExactTime,
  formatNumber,
  formatRelativeTime,
  formatShortHash,
} from '../lib/format';
import {
  IconAlert,
  IconBranch,
  IconCheck,
  IconClock,
  IconCode,
  IconExternal,
  IconFile,
  IconFlask,
  IconFolderOpen,
  IconInfo,
  IconSpark,
  IconX,
} from '../lib/icons';
import { statusMeta } from '../lib/status';
import { StatusBadge } from './StatusBadge';

interface DetailDrawerProps {
  item: DashboardProject | null;
  rules: RuleConfig;
  onClose: () => void;
  onReveal: (path: string) => void;
}

export function DetailDrawer({ item, rules, onClose, onReveal }: DetailDrawerProps) {
  useEffect(() => {
    if (!item) return;
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, [item, onClose]);

  if (!item) return null;

  const { project, assessment } = item;
  const meta = statusMeta(assessment.status);
  const { structure, git } = project;

  return (
    <div className="drawer-layer">
      <div className="drawer-backdrop" onClick={onClose} />
      <aside className="drawer" role="dialog" aria-modal="true" aria-label={`${project.name} 详情`}>
        <div className="drawer__header">
          <div className="drawer__header-main">
            <div className="drawer__title-row">
              <h2 className="drawer__title" title={project.name}>
                {project.name}
              </h2>
              <StatusBadge status={assessment.status} label={assessment.status_label} size="md" />
            </div>
            <div className="drawer__path-row">
              <IconFolderOpen size={14} />
              <span className="drawer__path" title={project.path}>
                {project.path}
              </span>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} title="关闭 (Esc)" aria-label="关闭详情">
            <IconX size={17} />
          </button>
        </div>

        <div className="drawer__body">
          <div className="drawer__actions">
            <button type="button" className="btn btn--secondary" onClick={() => onReveal(project.path)}>
              <IconExternal size={14} /> 在资源管理器中定位
            </button>
            <span className="drawer__score num">关注评分 {assessment.score}</span>
          </div>

          <section className="drawer-section">
            <h3 className="drawer-section__title">状态判定</h3>
            <ul className="reason-list">
              {assessment.reasons.length > 0 ? (
                assessment.reasons.map((reason, index) => (
                  <li key={`${reason}-${index}`} className={`reason-item ${meta.className}`}>
                    {assessment.status === 'attention' ? <IconAlert size={14} /> : <IconSpark size={14} />}
                    <span>{reason}</span>
                  </li>
                ))
              ) : (
                <li className="reason-item status-active">
                  <IconCheck size={14} />
                  <span>未发现需要关注的问题</span>
                </li>
              )}
            </ul>
          </section>

          <div className="drawer-stats">
            <div className="drawer-stat">
              <span className="drawer-stat__label">TODO / FIXME</span>
              <strong className="drawer-stat__value num">{formatNumber(project.todo_count)}</strong>
            </div>
            <div className="drawer-stat">
              <span className="drawer-stat__label">未提交文件</span>
              <strong className="drawer-stat__value num">
                {git.is_repo ? formatNumber(git.dirty_files) : '—'}
              </strong>
            </div>
            <div className="drawer-stat">
              <span className="drawer-stat__label">文件总数</span>
              <strong className="drawer-stat__value num">{formatNumber(structure.file_count)}</strong>
            </div>
            <div className="drawer-stat">
              <span className="drawer-stat__label">最近改动</span>
              <strong className="drawer-stat__value drawer-stat__value--text">
                {formatRelativeTime(project.last_modified)}
              </strong>
            </div>
          </div>

          <section className="drawer-section">
            <h3 className="drawer-section__title">项目特征</h3>
            <div className="tag-row">
              {project.markers.length > 0 ? (
                project.markers.map((marker) => (
                  <span className="tag tag--marker" key={marker}>
                    {marker}
                  </span>
                ))
              ) : (
                <span className="text-muted">无</span>
              )}
            </div>
            <div className="drawer-kv">
              <div className="drawer-kv__row">
                <span>语言</span>
                <div className="tag-row">
                  {structure.languages.length > 0 ? (
                    structure.languages.map((lang) => (
                      <span className="tag tag--language" key={lang}>
                        {lang}
                      </span>
                    ))
                  ) : (
                    <span className="text-muted">未识别</span>
                  )}
                </div>
              </div>
              <div className="drawer-kv__row">
                <span>技术栈</span>
                <div className="tag-row">
                  {structure.tech_stack.length > 0 ? (
                    structure.tech_stack.map((tech) => (
                      <span className="tag tag--tech" key={tech}>
                        {tech}
                      </span>
                    ))
                  ) : (
                    <span className="text-muted">未识别</span>
                  )}
                </div>
              </div>
              <div className="drawer-kv__row">
                <span>文档 / 测试</span>
                <div className="tag-row">
                  <span className={`check-chip ${structure.has_readme ? 'check-chip--ok' : 'check-chip--missing'}`}>
                    <IconFile size={12} /> README{' '}
                    {structure.has_readme ? '已检测到' : rules.check_readme ? '缺失' : '未启用检查'}
                  </span>
                  <span className={`check-chip ${structure.has_tests ? 'check-chip--ok' : 'check-chip--missing'}`}>
                    <IconFlask size={12} /> 测试 {structure.has_tests ? '已检测到' : rules.check_tests ? '未检测到' : '未启用检查'}
                  </span>
                </div>
              </div>
            </div>
          </section>

          <section className="drawer-section">
            <h3 className="drawer-section__title">依赖清单</h3>
            <div className="tag-row tag-row--scroll">
              {structure.dependencies.length > 0 ? (
                structure.dependencies.map((dep) => (
                  <span className="tag tag--dependency" key={dep}>
                    {dep}
                  </span>
                ))
              ) : (
                <span className="text-muted">未从常见清单文件中解析到依赖</span>
              )}
            </div>
          </section>

          <section className="drawer-section">
            <h3 className="drawer-section__title">Git 摘要</h3>
            {git.is_repo ? (
              <div className="drawer-kv">
                <div className="drawer-kv__row">
                  <span>当前分支</span>
                  <span className="drawer-kv__value">
                    <IconBranch size={13} /> {git.branch ?? '—'}
                  </span>
                </div>
                <div className="drawer-kv__row">
                  <span>改动 / 暂存</span>
                  <span className="drawer-kv__value num">
                    {git.dirty_files} 个文件 · {git.stash_count} 个 stash
                  </span>
                </div>
                <div className="drawer-kv__row">
                  <span>同步状态</span>
                  <span className="drawer-kv__value num">
                    领先 {git.ahead} · 落后 {git.behind} · 近 30 天 {git.commits_30d} 次提交
                  </span>
                </div>
                <div className="drawer-kv__row">
                  <span>最近提交</span>
                  <span className="drawer-kv__value drawer-kv__value--wrap">
                    {git.last_commit_message ?? '暂无提交'}
                    {git.last_commit_time ? (
                      <small>
                        <IconClock size={11} /> {formatRelativeTime(git.last_commit_time)} ·{' '}
                        {formatExactTime(git.last_commit_time)}
                      </small>
                    ) : null}
                  </span>
                </div>
                <div className="drawer-kv__row">
                  <span>HEAD</span>
                  <span className="mono">{formatShortHash(git.head_hash)}</span>
                </div>
              </div>
            ) : (
              <div className="drawer-empty-inline">未检测到 Git 仓库</div>
            )}
          </section>

          <section className="drawer-section">
            <h3 className="drawer-section__title">采集信息</h3>
            <div className="drawer-kv">
              <div className="drawer-kv__row">
                <span>最近扫描</span>
                <span className="drawer-kv__value">{formatExactTime(project.scanned_at)}</span>
              </div>
              <div className="drawer-kv__row">
                <span>静态数据</span>
                <span className="drawer-kv__value">{project.cached ? '复用缓存（增量）' : '本次重新解析'}</span>
              </div>
              {project.error ? (
                <div className="drawer-kv__row">
                  <span>采集异常</span>
                  <span className="drawer-kv__value drawer-error-text">{project.error}</span>
                </div>
              ) : null}
            </div>
          </section>

          <section className="drawer-placeholder">
            <div className="drawer-placeholder__icon">
              <IconInfo size={16} />
            </div>
            <div>
              <div className="drawer-placeholder__title">更多能力即将上线</div>
              <div className="drawer-placeholder__text">提交记录 / TODO 跳转 / 备注将在 M3 接入</div>
            </div>
          </section>
        </div>
      </aside>
    </div>
  );
}
