import { useEffect, useRef, useState } from 'react';
import {
  aiAnalyzeProject,
  errorMessage,
  getRecentCommits,
  type AiAnalysis,
  type CommitItem,
  type DashboardProject,
  type RuleConfig,
} from '../lib/api';
import {
  formatExactTime,
  formatNumber,
  formatRelativeTime,
  formatShortHash,
  projectLocation,
} from '../lib/format';
import {
  IconAlert,
  IconArrowRight,
  IconBranch,
  IconCheck,
  IconClock,
  IconExternal,
  IconFile,
  IconFlask,
  IconFolderOpen,
  IconSpark,
  IconX,
} from '../lib/icons';
import { statusMeta } from '../lib/status';
import { StatusBadge } from '../components/StatusBadge';
import { ProjectTodos } from './ProjectTodos';

interface DetailDrawerProps {
  item: DashboardProject;
  aiEnabled: boolean;
  rules: RuleConfig;
  note: string;
  onClose: () => void;
  onReveal: (path: string) => void;
  onSaveNote: (projectId: string, content: string) => Promise<void>;
  onOpenTodo: (projectPath: string, file: string, line: number) => void;
  onNavigateAi: () => void;
  onToast: (message: string, kind?: 'success' | 'error') => void;
}

function ProjectInsight({
  projectId,
  onNavigateAi,
  onToast,
}: Pick<DetailDrawerProps, 'onNavigateAi' | 'onToast'> & { projectId: string }) {
  const [analysis, setAnalysis] = useState<AiAnalysis | null>(null);
  const [phase, setPhase] = useState<'idle' | 'running' | 'stopping' | 'stopped'>('idle');
  const [partial, setPartial] = useState('');
  const analyzing = phase === 'running' || phase === 'stopping';
  const [analysisError, setAnalysisError] = useState<string | null>(null);
  const active = useRef<ReturnType<typeof aiAnalyzeProject> | null>(null);
  const stopping = useRef(false);

  // The drawer is keyed by project. Detach before cancelling to ignore late messages.
  useEffect(() => () => {
    const job = active.current;
    active.current = null;
    if (job && !stopping.current) {
      void job.cancel().catch((err) => console.warn('关闭详情时未能取消本地分析', err));
    }
  }, [projectId]);

  function analysisButtonLabel() {
    if (phase === 'stopping') return '正在停止…';
    if (analyzing) return '停止生成';
    return analysis || phase === 'stopped' || analysisError ? '重新生成' : 'AI 洞察';
  }

  function progressLabel() {
    if (phase === 'stopped') return partial ? '已停止 · 以下为未完成的内容' : '已停止生成';
    if (phase === 'stopping') return '正在停止…';
    return partial ? '正在生成…' : '正在调用本地模型…（首次启动可能需数十秒）';
  }

  const stopAnalysis = async () => {
    const job = active.current;
    if (!job || stopping.current) return;
    stopping.current = true;
    setPhase('stopping');
    try {
      await job.cancel();
    } catch {
      if (active.current !== job) return;
      stopping.current = false;
      setPhase('running');
      onToast('未能停止生成，请重试', 'error');
    }
  };

  const handleAnalyze = async () => {
    if (active.current) return;
    stopping.current = false;
    setPhase('running');
    setAnalysis(null);
    setAnalysisError(null);
    setPartial('');
    const job = aiAnalyzeProject(projectId, (delta) => {
      if (active.current === job && !stopping.current) setPartial((prev) => prev + delta);
    });
    active.current = job;
    try {
      const result = await job.result;
      if (active.current !== job || stopping.current) return;
      setAnalysis(result);
      onToast('AI 洞察已生成', 'success');
    } catch (err) {
      if (active.current !== job || stopping.current) return;
      const text = errorMessage(err, '本地模型调用失败，请检查本地 AI 设置');
      setAnalysisError(text);
    } finally {
      if (active.current === job) {
        active.current = null;
        setPhase(stopping.current ? 'stopped' : 'idle');
      }
    }
  };

  return (
    <section className="drawer-section">
      <div className="drawer-section__head">
        <h3 className="drawer-section__title">AI 洞察</h3>
        <button
          type="button"
          className="btn btn--secondary btn--sm"
          disabled={phase === 'stopping'}
          onClick={analyzing ? stopAnalysis : handleAnalyze}
        >
          {analyzing ? <IconX size={13} /> : <IconSpark size={13} />}
          {analysisButtonLabel()}
        </button>
      </div>
      {analyzing || phase === 'stopped' ? (
        <div className="ai-insight">
          <div className="ai-insight__meta" role="status">
            {analyzing && <span className="spinner spinner--sm" />}
            {progressLabel()}
          </div>
          {partial && <div className="ai-insight__summary">{partial}</div>}
        </div>
      ) : analysisError ? (
        <div className="ai-insight ai-insight--error" role="alert">
          <IconAlert size={14} />
          <div className="ai-insight__body">
            <div>{analysisError}</div>
            <button type="button" className="ai-insight__link" onClick={onNavigateAi}>
              前往本地 AI 设置 <IconArrowRight size={12} />
            </button>
          </div>
        </div>
      ) : analysis ? (
        <div className="ai-insight">
          <div className="ai-insight__meta">
            <IconSpark size={12} />
            <span>本地 AI 生成</span>
            <span>·</span>
            <span>
              {formatExactTime(
                analysis.created_at > 1e12
                  ? Math.floor(analysis.created_at / 1000)
                  : analysis.created_at,
              )}
            </span>
          </div>
          <div className="ai-insight__summary">{analysis.summary}</div>
        </div>
      ) : (
        <div className="drawer-empty-inline">
          仅调用本机模型。分析会使用已保存的备注和最多 12 条待办。
        </div>
      )}
    </section>
  );
}

export function DetailDrawer({
  item,
  aiEnabled,
  rules,
  note,
  onClose,
  onReveal,
  onSaveNote,
  onOpenTodo,
  onNavigateAi,
  onToast,
}: DetailDrawerProps) {
  const projectId = item.project.id;
  const projectPath = item.project.path;
  const head = item.project.git.is_repo ? item.project.git.head_hash : null;
  const closeButton = useRef<HTMLButtonElement>(null);

  const [showPath, setShowPath] = useState(false);
  // The parent keys drawers by project. Follow refreshed notes until the user
  // starts editing, then leave their draft alone until the save succeeds.
  const [noteDraft, setNoteDraft] = useState<string | null>(null);
  const draft = noteDraft ?? note;
  const [savingNote, setSavingNote] = useState(false);
  const [commits, setCommits] = useState<CommitItem[]>([]);
  const [commitsStatus, setCommitsStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [commitsError, setCommitsError] = useState<string | null>(null);
  const [commitReload, setCommitReload] = useState(0);

  // 切换项目/关闭抽屉时取消过期请求并清空残留状态，避免提交记录竞态
  useEffect(() => {
    if (!projectPath || !head) {
      setCommits([]);
      setCommitsStatus('ready');
      setCommitsError(null);
      return;
    }
    let cancelled = false;
    setCommits([]);
    setCommitsStatus('loading');
    setCommitsError(null);
    getRecentCommits(projectPath, 12)
      .then((list) => {
        if (cancelled) return;
        // A known HEAD implies at least one commit. Git can also return an
        // empty list on timeout or when the repository has changed since scanning.
        if (!list.length) {
          setCommitsError('未能读取最近提交，请重试或返回总览刷新项目。');
          setCommitsStatus('error');
          return;
        }
        setCommits(list);
        setCommitsStatus('ready');
      })
      .catch((err) => {
        if (cancelled) return;
        setCommitsError(errorMessage(err, '读取失败，请稍后重试'));
        setCommitsStatus('error');
      });
    return () => {
      cancelled = true;
    };
  }, [projectPath, head, commitReload]);

  useEffect(() => {
    closeButton.current?.focus();
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.isComposing) onClose();
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, [onClose]);

  const { project, assessment } = item;
  const meta = statusMeta(assessment.status);
  const { structure, git } = project;
  const noteDirty = draft !== note;

  const handleSaveNote = async () => {
    if (savingNote || !noteDirty) return;
    setSavingNote(true);
    try {
      await onSaveNote(project.id, draft);
      setNoteDraft(null);
      onToast('备注已保存', 'success');
    } catch (err) {
      onToast(errorMessage(err, '备注未保存，请重试'), 'error');
    } finally {
      setSavingNote(false);
    }
  };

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
              <span className={showPath ? 'drawer__path--full' : 'drawer__path'}>
                {showPath ? project.path : projectLocation(project.path)}
              </span>
              <button type="button" className="drawer__path-toggle" aria-expanded={showPath}
                onClick={() => setShowPath((current) => !current)}>
                {showPath ? '收起路径' : '查看完整路径'}
              </button>
            </div>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} ref={closeButton} title="关闭 (Esc)" aria-label="关闭详情">
            <IconX size={17} />
          </button>
        </div>

        <div className="drawer__body">
          <div className="drawer__actions">
            <button type="button" className="btn btn--secondary" onClick={() => onReveal(project.path)}>
              <IconExternal size={14} /> 在资源管理器中定位
            </button>
            <span className="drawer-section__hint" title={formatExactTime(project.scanned_at)}>
              更新于 {formatRelativeTime(project.scanned_at)}
            </span>
          </div>

          <section className="drawer-section">
            <h3 className="drawer-section__title">项目动态</h3>
            {project.error && (
              <p className="drawer-error-text" role="alert">部分信息未能读取，请检查项目目录后刷新。</p>
            )}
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

          {aiEnabled && (
            <ProjectInsight projectId={projectId} onNavigateAi={onNavigateAi} onToast={onToast} />
          )}

          <div className="drawer-stats">
            <div className="drawer-stat">
              <span className="drawer-stat__label">待办标记</span>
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
              {(rules.check_readme || rules.check_tests) && (
                <div className="drawer-kv__row">
                  <span>{rules.check_readme && rules.check_tests ? '文档 / 测试' : rules.check_readme ? '文档' : '测试'}</span>
                  <div className="tag-row">
                    {rules.check_readme && (
                      <span className={`check-chip ${structure.has_readme ? 'check-chip--ok' : 'check-chip--missing'}`}>
                        <IconFile size={12} /> README {structure.has_readme ? '已检测到' : '缺失'}
                      </span>
                    )}
                    {rules.check_tests && (
                      <span className={`check-chip ${structure.has_tests ? 'check-chip--ok' : 'check-chip--missing'}`}>
                        <IconFlask size={12} /> 测试 {structure.has_tests ? '已检测到' : '未检测到'}
                      </span>
                    )}
                  </div>
                </div>
              )}
            </div>
          </section>

          {structure.dependencies.length > 0 && (
            <section className="drawer-section">
              <h3 className="drawer-section__title">依赖清单</h3>
              <div className="tag-row tag-row--scroll">
                {structure.dependencies.map((dep) => (
                  <span className="tag tag--dependency" key={dep}>
                    {dep}
                  </span>
                ))}
              </div>
            </section>
          )}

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
              </div>
            ) : (
              <div className="drawer-empty-inline">未检测到 Git 仓库</div>
            )}
          </section>

          <section className="drawer-section">
            <div className="drawer-section__head">
              <h3 className="drawer-section__title">我的备注</h3>
              <span className={`drawer-note__status ${noteDirty ? 'drawer-note__status--dirty' : 'drawer-note__status--saved'}`}>
                {savingNote ? '保存中' : noteDirty ? '未保存' : '已保存'}
              </span>
            </div>
            <textarea
              aria-label="我的备注"
              className="drawer-note__input"
              rows={4}
              value={draft}
              disabled={savingNote}
              placeholder="记录项目进度、下一步计划或注意事项…"
              onChange={(event) => setNoteDraft(event.target.value === note ? null : event.target.value)}
              onKeyDown={(event) => {
                if ((event.ctrlKey || event.metaKey) && event.key === 'Enter' && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  void handleSaveNote();
                }
              }}
            />
            <div className="drawer-note__foot">
              <span className="drawer-note__hint">Ctrl+Enter 保存 · 留空保存可清除备注</span>
              <button
                type="button"
                className="btn btn--primary btn--sm"
                disabled={savingNote || !noteDirty}
                onClick={() => void handleSaveNote()}
              >
                {savingNote ? <span className="spinner spinner--sm" /> : <IconCheck size={13} />}
                {savingNote ? '保存中…' : '保存备注'}
              </button>
            </div>
          </section>

          <ProjectTodos key={project.fingerprint} project={project} onOpenTodo={onOpenTodo} />

          {git.is_repo && (
            <section className="drawer-section">
              <div className="drawer-section__head">
                <h3 className="drawer-section__title">最近提交</h3>
                {commitsStatus === 'ready' && commits.length > 0 ? (
                  <span className="drawer-section__hint num">最近 {commits.length} 条</span>
                ) : null}
              </div>
              {commitsStatus === 'loading' ? (
                <div className="drawer-empty-inline drawer-empty-inline--loading">
                  <span className="spinner spinner--sm" /> 正在读取提交记录…
                </div>
              ) : commitsStatus === 'error' ? (
                <div className="drawer-commit-error" role="alert">
                  <IconAlert size={14} />
                  <span>{commitsError}</span>
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={() => setCommitReload((value) => value + 1)}
                  >
                    重试
                  </button>
                </div>
              ) : commits.length === 0 ? (
                <div className="drawer-empty-inline">
                  暂无提交记录（空仓库）
                </div>
              ) : (
                <ul className="drawer-commit-list">
                  {commits.map((commit, index) => (
                    <li className="drawer-commit" key={commit.full_hash || `${commit.hash}-${index}`}>
                      <div className="drawer-commit__top">
                        <span className="drawer-commit__hash mono" title={commit.full_hash || commit.hash}>
                          {formatShortHash(commit.hash || commit.full_hash)}
                        </span>
                        <span className="drawer-commit__time" title={formatExactTime(commit.time)}>
                          <IconClock size={11} /> {formatRelativeTime(commit.time)}
                        </span>
                      </div>
                      <div className="drawer-commit__message">{commit.message}</div>
                      <div className="drawer-commit__author">{commit.author}</div>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}
        </div>
      </aside>
    </div>
  );
}
