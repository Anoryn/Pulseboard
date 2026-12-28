import { memo, type KeyboardEvent } from 'react';
import type { DashboardProject, RuleConfig } from '../lib/api';
import { formatNumber, formatRelativeTime } from '../lib/format';
import { statusMeta } from '../lib/status';
import {
  IconAlert,
  IconBranch,
  IconClock,
  IconCode,
  IconExternal,
  IconFile,
  IconFlask,
  IconFolderOpen,
  IconArrowRight,
  IconSpark,
} from '../lib/icons';
import { StatusBadge } from './StatusBadge';

interface ProjectCardProps {
  item: DashboardProject;
  rules: RuleConfig;
  onOpen: (item: DashboardProject) => void;
  onReveal: (path: string) => void;
}

const MAX_TAGS = 4;

export const ProjectCard = memo(function ProjectCard({
  item,
  rules,
  onOpen,
  onReveal,
}: ProjectCardProps) {
  const { project, assessment } = item;
  const meta = statusMeta(assessment.status);
  const seen = new Set<string>();
  const unique = (items: string[]) =>
    items.filter((name) => {
      const key = name.toLowerCase();
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  const uniqueLanguages = unique(project.structure.languages);
  const uniqueTech = unique(project.structure.tech_stack);
  const languages = uniqueLanguages.slice(0, 2);
  const tech = uniqueTech.slice(0, MAX_TAGS - languages.length);
  const hiddenCount =
    Math.max(0, uniqueLanguages.length - languages.length) +
    Math.max(0, uniqueTech.length - tech.length);
  const reason = assessment.reasons[0] ?? '暂未发现需要关注的问题';

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    // 内部「定位」按钮的键盘事件不应冒泡触发打开详情
    if (event.target !== event.currentTarget || event.nativeEvent.isComposing) return;
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onOpen(item);
    }
  };

  return (
    <article
      className="project-card"
      role="button"
      tabIndex={0}
      aria-label={`查看项目 ${project.name} 详情`}
      onClick={() => onOpen(item)}
      onKeyDown={handleKeyDown}
    >
      <div className="project-card__top">
        <h3 className="project-card__name" title={project.name}>
          {project.name}
        </h3>
        <StatusBadge status={assessment.status} label={assessment.status_label} />
      </div>

      <button
        type="button"
        className="project-card__path"
        title={`在资源管理器中定位：${project.path}`}
        onClick={(event) => {
          event.stopPropagation();
          onReveal(project.path);
        }}
      >
        <IconFolderOpen size={13} />
        <span className="project-card__path-text">{project.path}</span>
        <IconExternal size={12} className="project-card__path-icon" />
      </button>

      <div className={`project-card__reason ${meta.className}`}>
        {assessment.status === 'attention' ? <IconAlert size={14} /> : <IconSpark size={14} />}
        <span title={reason}>{reason}</span>
      </div>

      <div className="project-card__tags">
        {languages.map((lang) => (
          <span className="tag tag--language" key={`lang-${lang}`}>
            {lang}
          </span>
        ))}
        {tech.map((name) => (
          <span className="tag tag--tech" key={`tech-${name}`}>
            {name}
          </span>
        ))}
        {hiddenCount > 0 ? <span className="tag tag--more">+{hiddenCount}</span> : null}
        {languages.length === 0 && tech.length === 0 ? (
          <span className="tag tag--empty">未识别语言</span>
        ) : null}
      </div>

      <div className="project-card__metrics">
        <div className="project-card__metric" title={`TODO / FIXME / HACK 共 ${project.todo_count} 条`}>
          <IconCode size={14} />
          <strong className="num">{formatNumber(project.todo_count)}</strong>
          <span>TODO</span>
        </div>
        <div
          className="project-card__metric"
          title={project.git.is_repo ? `${project.git.dirty_files} 个未提交或改动文件` : '非 Git 仓库'}
        >
          <IconFile size={14} />
          <strong className="num">{project.git.is_repo ? formatNumber(project.git.dirty_files) : '—'}</strong>
          <span>未提交</span>
        </div>
        <div className="project-card__metric" title={`最近改动：${formatRelativeTime(project.last_modified)}`}>
          <IconClock size={14} />
          <strong className="project-card__metric-time">{formatRelativeTime(project.last_modified)}</strong>
          <span>最近改动</span>
        </div>
        <div className="project-card__metric" title={project.git.branch ?? '无 Git 分支'}>
          <IconBranch size={14} />
          <strong className="project-card__metric-branch">{project.git.branch ?? '非 Git'}</strong>
          <span>分支</span>
        </div>
      </div>

      <div className="project-card__foot">
        <div className="project-card__hints">
          {rules.check_readme && !project.structure.has_readme ? (
            <span className="hint-chip" title="缺少 README 文档">
              <IconFile size={12} /> 缺 README
            </span>
          ) : null}
          {rules.check_tests && !project.structure.has_tests ? (
            <span className="hint-chip" title="未检测到测试文件">
              <IconFlask size={12} /> 缺测试
            </span>
          ) : null}
          {project.error ? (
            <span className="hint-chip hint-chip--error" title={project.error}>
              <IconAlert size={12} /> 采集异常
            </span>
          ) : null}
        </div>
        <span className="project-card__more">
          详情 <IconArrowRight size={13} />
        </span>
      </div>
    </article>
  );
});
