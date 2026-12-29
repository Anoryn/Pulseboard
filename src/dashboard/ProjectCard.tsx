import { memo } from 'react';
import type { DashboardProject, RuleConfig } from '../lib/api';
import { formatNumber, formatRelativeTime, projectLocation } from '../lib/format';
import { projectHints, projectTags, statusMeta } from '../lib/status';
import {
  IconAlert,
  IconBranch,
  IconClock,
  IconExternal,
  IconFile,
  IconFlask,
  IconFolderOpen,
  IconCheck,
} from '../lib/icons';
import { StatusBadge } from '../components/StatusBadge';

interface ProjectCardProps {
  item: DashboardProject;
  rules: RuleConfig;
  onOpen: (item: DashboardProject) => void;
  onReveal: (path: string) => void;
}

const MAX_TAGS = 3;

export const ProjectCard = memo(function ProjectCard({
  item,
  rules,
  onOpen,
  onReveal,
}: ProjectCardProps) {
  const { project, assessment } = item;
  const meta = statusMeta(assessment.status);
  const { labels, title, hiddenCount } = projectTags(project.structure, MAX_TAGS);
  const reason = assessment.reasons[0] ?? '暂未发现需要关注的问题';

  const branch = project.git.is_repo ? project.git.branch ?? '分离 HEAD' : '非 Git';
  const lastModified = formatRelativeTime(project.last_modified);
  const { missingReadme, missingTests } = projectHints(item, rules);
  const ReasonIcon = assessment.status === 'attention' ? IconAlert
    : assessment.status === 'active' ? IconCheck : IconClock;

  return (
    <article className="project-card">
      <div className="project-card__top">
        <h2 className="project-card__name">
          <button
            type="button"
            className="project-card__open"
            title={project.name}
            aria-label={`查看项目 ${project.name} 详情`}
            onClick={() => onOpen(item)}
          >
            {project.name}
          </button>
        </h2>
        <StatusBadge status={assessment.status} label={assessment.status_label} />
      </div>

      <button
        type="button"
        className="project-card__path"
        title={`在资源管理器中定位：${project.name}`}
        onClick={() => onReveal(project.path)}
      >
        <IconFolderOpen size={13} />
        <span className="project-card__path-text">{projectLocation(project.path)}</span>
        <IconExternal size={12} className="project-card__path-icon" />
      </button>

      <div className={`project-card__reason ${meta.className}`}>
        <ReasonIcon size={15} />
        <span title={reason}>{reason}</span>
      </div>

      <div className="project-card__tags" title={title}>
        {labels.map(({ name, type }) => (
          <span className={`tag tag--${type}`} key={name}>{name}</span>
        ))}
        {hiddenCount > 0 && <span className="tag tag--more">+{hiddenCount}</span>}
        {!labels.length && <span className="tag tag--empty">未识别语言</span>}
      </div>

      <div className="project-card__metrics">
        <div className="project-card__metric" title={`TODO / FIXME / HACK 共 ${project.todo_count} 条`}>
          <strong className="num">{formatNumber(project.todo_count)}</strong>
          <span>待办</span>
        </div>
        <div
          className="project-card__metric"
          title={project.git.is_repo ? `${project.git.dirty_files} 个未提交或改动文件` : '非 Git 仓库'}
        >
          <strong className="num">{project.git.is_repo ? formatNumber(project.git.dirty_files) : '—'}</strong>
          <span>未提交</span>
        </div>
        <div className="project-card__metric">
          <strong className="project-card__metric-time">{lastModified}</strong>
          <span>最近改动</span>
        </div>
      </div>

      <div className="project-card__foot">
        <div className="project-card__branch" title={branch}>
          <IconBranch size={14} />
          <span>{branch}</span>
        </div>
        {missingReadme && (
          <span className="hint-chip"><IconFile size={12} /> 缺 README</span>
        )}
        {missingTests && (
          <span className="hint-chip"><IconFlask size={12} /> 缺测试</span>
        )}
        {project.error && (
          <span className="hint-chip hint-chip--error" title="部分信息未能读取，请检查项目目录后刷新">
            <IconAlert size={12} /> 信息不完整
          </span>
        )}
      </div>
    </article>
  );
});
