import { memo } from 'react';
import type { DashboardProject, RuleConfig } from '../lib/api';
import { formatNumber, formatRelativeTime } from '../lib/format';
import { IconExternal, IconFolderOpen } from '../lib/icons';
import { StatusBadge } from './StatusBadge';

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
  return (
    <div className="project-table-wrap">
      <table className="project-table">
        <thead>
          <tr>
            <th>项目</th>
            <th>状态</th>
            <th>判定依据</th>
            <th>语言 / 技术栈</th>
            <th className="align-right">TODO</th>
            <th className="align-right">未提交</th>
            <th className="align-right">最近改动</th>
            <th>分支</th>
            <th>提示</th>
          </tr>
        </thead>
        <tbody>
          {items.map((item) => {
            const { project, assessment } = item;
            return (
              <tr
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
                    title={`在资源管理器中定位：${project.path}`}
                    onClick={(event) => {
                      event.stopPropagation();
                      onReveal(project.path);
                    }}
                  >
                    <IconFolderOpen size={12} />
                    <span>{project.path}</span>
                    <IconExternal size={11} />
                  </button>
                </td>
                <td>
                  <StatusBadge status={assessment.status} label={assessment.status_label} />
                </td>
                <td className="cell-reason" title={assessment.reasons.join('；')}>
                  {assessment.reasons[0] ?? '暂无异常'}
                </td>
                <td>
                  <div className="cell-tags">
                    {(() => {
                      const seen = new Set<string>();
                      const unique = [...project.structure.languages, ...project.structure.tech_stack]
                        .filter((name) => {
                          const key = name.toLowerCase();
                          if (seen.has(key)) return false;
                          seen.add(key);
                          return true;
                        })
                        .slice(0, 4);
                      return unique.length > 0 ? (
                        unique.map((name, idx) => (
                          <span
                            className={idx < 2 ? 'tag tag--language' : 'tag tag--tech'}
                            key={`tag-${name}`}
                          >
                            {name}
                          </span>
                        ))
                      ) : (
                        <span className="text-muted">—</span>
                      );
                    })()}
                  </div>
                </td>
                <td className="align-right num">{formatNumber(project.todo_count)}</td>
                <td className="align-right num">
                  {project.git.is_repo ? formatNumber(project.git.dirty_files) : '—'}
                </td>
                <td className="align-right text-muted">{formatRelativeTime(project.last_modified)}</td>
                <td className="cell-branch" title={project.git.branch ?? '非 Git 仓库'}>
                  {project.git.branch ?? '—'}
                </td>
                <td>
                  <div className="cell-tags">
                    {rules.check_readme && !project.structure.has_readme ? (
                      <span className="hint-chip">缺 README</span>
                    ) : null}
                    {rules.check_tests && !project.structure.has_tests ? (
                      <span className="hint-chip">缺测试</span>
                    ) : null}
                    {project.structure.has_readme && project.structure.has_tests ? (
                      <span className="text-muted">—</span>
                    ) : null}
                  </div>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
});
