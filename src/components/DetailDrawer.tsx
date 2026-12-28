import { useEffect, useRef, useState } from 'react';
import {
  aiAnalyzeProject,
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
import { StatusBadge } from './StatusBadge';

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

function toRelativePath(projectPath: string, file: string): string {
  const normalizedFile = file.replace(/\\/g, '/');
  const normalizedRoot = projectPath.replace(/\\/g, '/').replace(/\/+$/, '');
  const prefix = `${normalizedRoot.toLowerCase()}/`;
  if (normalizedFile.toLowerCase().startsWith(prefix)) {
    return normalizedFile.slice(prefix.length);
  }
  return file;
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
  const head = item.project.git.head_hash;
  const closeButton = useRef<HTMLButtonElement>(null);

  const [draft, setDraft] = useState(note);
  const [savingNote, setSavingNote] = useState(false);
  const [commits, setCommits] = useState<CommitItem[]>([]);
  const [commitsStatus, setCommitsStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [commitsError, setCommitsError] = useState<string | null>(null);
  const [commitReload, setCommitReload] = useState(0);
  const [analysis, setAnalysis] = useState<AiAnalysis | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [analysisError, setAnalysisError] = useState<string | null>(null);
  const analysisSeqRef = useRef(0);

  // 切换项目或卸载时取消过期的 AI 洞察请求并重置状态
  useEffect(() => {
    setAnalysis(null);
    setAnalyzing(false);
    setAnalysisError(null);
    return () => {
      analysisSeqRef.current += 1;
    };
  }, [projectId]);

  // 切换项目或保存结果同步时刷新草稿
  useEffect(() => {
    setDraft(note);
  }, [projectId, note]);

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
        setCommits(list);
        setCommitsStatus('ready');
      })
      .catch((err) => {
        if (cancelled) return;
        setCommitsError(err instanceof Error ? err.message : '读取失败，请稍后重试');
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
  const visibleTodos = project.todos.slice(0, 30);
  const hiddenTodoCount = Math.max(0, project.todo_count - visibleTodos.length);

  const handleSaveNote = async () => {
    if (savingNote) return;
    setSavingNote(true);
    try {
      await onSaveNote(project.id, draft);
      onToast('备注已保存', 'success');
    } catch (err) {
      onToast(
        `备注保存失败：${err instanceof Error ? err.message : '请稍后重试'}`,
        'error',
      );
    } finally {
      setSavingNote(false);
    }
  };

  const handleAnalyze = async () => {
    if (!aiEnabled || analyzing) return;
    const seq = ++analysisSeqRef.current;
    const targetId = item.project.id;
    setAnalyzing(true);
    setAnalysis(null);
    setAnalysisError(null);
    try {
      const result = await aiAnalyzeProject(targetId);
      if (seq !== analysisSeqRef.current) return;
      setAnalysis(result);
      onToast('AI 洞察已生成', 'success');
    } catch (err) {
      if (seq !== analysisSeqRef.current) return;
      const text = err instanceof Error ? err.message : '本地模型调用失败，请检查本地 AI 设置';
      setAnalysisError(text);
      onToast(`AI 洞察失败：${text}`, 'error');
    } finally {
      if (seq === analysisSeqRef.current) setAnalyzing(false);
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
              <span className="drawer__path" title={project.path}>
                {project.path}
              </span>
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

          <section className="drawer-section">
            <div className="drawer-section__head">
              <h3 className="drawer-section__title">AI 洞察</h3>
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                disabled={analyzing}
                onClick={aiEnabled ? () => void handleAnalyze() : onNavigateAi}
              >
                {analyzing ? <span className="spinner spinner--sm" /> : <IconSpark size={13} />}
                {analyzing ? '分析中…' : aiEnabled ? 'AI 洞察' : '设置本地 AI'}
              </button>
            </div>
            {analyzing ? (
              <div className="ai-insight ai-insight--loading">
                <span className="spinner spinner--sm" />
                <span>正在调用本地模型…（首次启动可能需数十秒）</span>
              </div>
            ) : analysisError ? (
              <div className="ai-insight ai-insight--error" role="alert">
                <IconAlert size={14} />
                <div className="ai-insight__body">
                  <div>无法生成 AI 洞察：{analysisError}</div>
                  <button type="button" className="ai-insight__link" onClick={onNavigateAi}>
                    前往本地 AI 设置 <IconArrowRight size={12} />
                  </button>
                </div>
              </div>
            ) : analysis ? (
              <div className="ai-insight">
                <div className="ai-insight__meta">
                  <IconSpark size={12} />
                  <span title={analysis.model}>{analysis.model}</span>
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
                {aiEnabled ? '仅调用本机模型。分析会使用已保存的备注和最多 12 条待办。' : '按需推理已关闭。启用后可生成项目摘要和下一步建议。'}
              </div>
            )}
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
              placeholder="记录项目进度、下一步计划或注意事项…（Ctrl+Enter 保存）"
              onChange={(event) => setDraft(event.target.value)}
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
                disabled={savingNote}
                onClick={() => void handleSaveNote()}
              >
                {savingNote ? <span className="spinner spinner--sm" /> : <IconCheck size={13} />}
                {savingNote ? '保存中…' : '保存备注'}
              </button>
            </div>
          </section>

          <section className="drawer-section">
            <div className="drawer-section__head">
              <h3 className="drawer-section__title">TODO / FIXME</h3>
              <span className="drawer-section__hint num">{formatNumber(project.todo_count)} 处标记</span>
            </div>
            {visibleTodos.length === 0 ? (
              <div className="drawer-empty-inline">未发现 TODO / FIXME 标记</div>
            ) : (
              <>
                <ul className="drawer-todo-list">
                  {visibleTodos.map((todo, index) => {
                    const isFixme = todo.kind.toUpperCase().includes('FIXME');
                    const location = `${toRelativePath(project.path, todo.file)}:${todo.line}`;
                    return (
                      <li key={`${todo.file}-${todo.line}-${todo.kind}-${index}`}>
                        <button
                          type="button"
                          className="drawer-todo-row"
                          title={`打开 ${location}`}
                          onClick={() => onOpenTodo(project.path, todo.file, todo.line)}
                        >
                          <span className={`tag ${isFixme ? 'tag--fixme' : 'tag--todo'}`}>
                            {todo.kind}
                          </span>
                          <span className="drawer-todo-row__body">
                            <span className="drawer-todo-row__loc mono" title={location}>
                              {location}
                            </span>
                            <span className="drawer-todo-row__content">{todo.content}</span>
                          </span>
                          <IconExternal size={12} className="drawer-todo-row__icon" />
                        </button>
                      </li>
                    );
                  })}
                </ul>
                {hiddenTodoCount > 0 ? (
                  <div className="drawer-list-more">另有 {formatNumber(hiddenTodoCount)} 条未显示</div>
                ) : null}
              </>
            )}
          </section>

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
                <span>读取提交记录失败：{commitsError}</span>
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
                {git.is_repo ? '暂无提交记录（空仓库）' : '未检测到 Git 仓库，暂无提交记录'}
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
        </div>
      </aside>
    </div>
  );
}
