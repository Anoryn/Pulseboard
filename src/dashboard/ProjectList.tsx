import { memo } from 'react';
import type { DashboardProject, RuleConfig } from '../lib/api';
import { formatNumber, formatRelativeTime, projectLocation } from '../lib/format';
import { IconExternal, IconFolderOpen } from '../lib/icons';
import { projectHints, projectTags } from '../lib/status';
import { StatusBadge } from '../components/StatusBadge';

interface ProjectListProps {
  items: DashboardProject[];
  rules: RuleConfig;
  onOpen: (item: DashboardProject) => void;
  onReveal: (path: string) => void;
}

export const ProjectList = memo(function ProjectList({
  items,
  rules,
  onOpen,
  onReveal,
}: ProjectListProps) {
  const rows = items.map((item) => ({ item, ...projectHints(item, rules) }));
  const showHints = rows.some(({ missingReadme, missingTests }) => missingReadme || missingTests);

  return (
    <div className="project-table-wrap">
      <table className="project-table">
        <thead>
          <tr>
            <th>项目</th>
            <th>状态</th>
            <th>状态原因</th>
            <th>语言 / 技术栈</th>
            <th className="align-right">待办</th>
            <th className="align-right">未提交</th>
            <th className="align-right">最近改动</th>
            <th>分支</th>
            {showHints && <th>提示</th>}
          </tr>
        </thead>
        <tbody>
          {rows.map(({ item, missingReadme, missingTests }) => {
            const { project, assessment } = item;
            const { labels, title } = projectTags(project.structure, 2);
            return (
              <tr
                aria-label={project.name}
                key={project.id}
                tabIndex={0}
                onClick={() => onOpen(item)}
                onKeyDown={(event) => {
                  // 内部「定位」按钮的键盘事件不应冒泡触发打开详情
                  if (event.target !== event.currentTarget || event.nativeEvent.isComposing) return;
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault();
                    onOpen(item);
                  }
                }}
              >
                <td className="cell-project">
                  <div className="cell-project__name" title={project.name}>
                    {project.name}
                  </div>
                  <button
                    type="button"
                    className="cell-project__path"
                    title={`在资源管理器中定位：${project.name}`}
                    onClick={(event) => {
                      event.stopPropagation();
                      onReveal(project.path);
                    }}
                  >
                    <IconFolderOpen size={12} />
                    <span>{projectLocation(project.path)}</span>
                    <IconExternal size={11} />
                  </button>
                </td>
                <td>
                  <StatusBadge status={assessment.status} label={assessment.status_label} />
                  {project.error && <div className="drawer-error-text">信息不完整</div>}
                </td>
                <td className="cell-reason" title={assessment.reasons.join('；')}>
                  {assessment.reasons[0] ?? '暂无异常'}
                </td>
                <td>
                  <div className="cell-tags" title={title}>
                    {labels.length ? labels.map(({ name, type }) => (
                      <span className={`tag tag--${type}`} key={name}>{name}</span>
                    )) : <span className="text-muted">—</span>}
                  </div>
                </td>
                <td className="align-right num">{formatNumber(project.todo_count)}</td>
                <td className="align-right num">
                  {project.git.is_repo ? formatNumber(project.git.dirty_files) : '—'}
                </td>
                <td className="align-right text-muted">{formatRelativeTime(project.last_modified)}</td>
                <td className="cell-branch" title={project.git.branch ?? (project.git.is_repo ? '分离 HEAD' : '非 Git 仓库')}>
                  {project.git.branch ?? '—'}
                </td>
                {showHints && (
                  <td>
                    <div className="cell-tags">
                      {missingReadme && <span className="hint-chip">缺 README</span>}
                      {missingTests && <span className="hint-chip">缺测试</span>}
                      {!missingReadme && !missingTests && <span className="text-muted">—</span>}
                    </div>
                  </td>
                )}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
});
