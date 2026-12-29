import { useEffect, useState } from 'react';
import { errorMessage, getProjectTodos, MAX_PROJECT_TODOS, type ProjectInfo, type TodoItem } from '../lib/api';
import { IconExternal } from '../lib/icons';

const PAGE_SIZE = 30;

interface ProjectTodosProps {
  project: ProjectInfo;
  onOpenTodo: (path: string, file: string, line: number) => void;
}

export function ProjectTodos({ project, onOpenTodo }: ProjectTodosProps) {
  const { id, fingerprint, todo_count: total, todos: preview } = project;
  const needsMore = total > preview.length;
  const [all, setAll] = useState<TodoItem[] | null>(null);
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);
  const [kind, setKind] = useState('');
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(PAGE_SIZE);

  // Only fetch the full SQLite snapshot for the open drawer. The parent keys
  // this section by fingerprint, so a rescan discards outdated responses.
  useEffect(() => {
    if (!needsMore) return;
    let current = true;
    getProjectTodos(id, fingerprint)
      .then((todos) => {
        if (current) setAll(todos);
      })
      .catch((err) => {
        if (current) setError(errorMessage(err, '读取待办失败'));
      });
    return () => {
      current = false;
    };
  }, [id, fingerprint, needsMore, attempt]);

  const search = query.trim().toLowerCase();
  const searchPath = search.replace(/\\/g, '/');
  const matches = (all ?? preview).filter((todo) =>
    (!kind || todo.kind === kind) &&
    (!search || todo.content.toLowerCase().includes(search) ||
      `${todo.file}:${todo.line}`.toLowerCase().includes(searchPath)),
  );
  const remaining = matches.length - limit;
  const incomplete = needsMore && !all;
  return (
    <section className="drawer-section">
      <div className="drawer-section__head">
        <h3 className="drawer-section__title">待办标记</h3>
        <span className="drawer-section__hint num" role="status">
          {kind || search ? `匹配 ${matches.length} / ${incomplete ? preview.length : total} 条` : `${total} 处标记`}
          {total === MAX_PROJECT_TODOS && ` · 每个项目最多显示 ${MAX_PROJECT_TODOS} 条`}
        </span>
      </div>
      {total > 0 && (
        <div className="drawer-todo-filters">
          <input
            className="text-input"
            type="search"
            aria-label="搜索待办内容或文件路径"
            placeholder="搜索内容或文件路径…"
            value={query}
            onKeyDown={(event) => {
              if (event.key !== 'Escape' || event.nativeEvent.isComposing || !query) return;
              event.preventDefault();
              event.stopPropagation();
              setQuery('');
              setLimit(PAGE_SIZE);
            }}
            onChange={(event) => {
              setQuery(event.target.value);
              setLimit(PAGE_SIZE);
            }}
          />
          <div className="select-wrap">
            <select aria-label="标记类型" value={kind} onChange={(event) => {
              setKind(event.target.value);
              setLimit(PAGE_SIZE);
            }}>
              <option value="">全部类型</option>
              <option>TODO</option>
              <option>FIXME</option>
              <option>HACK</option>
            </select>
          </div>
        </div>
      )}
      {incomplete && (error ? (
        <div className="drawer-commit-error" role="alert">
          <span>仅显示前 {preview.length} 条中的结果。{error}</span>
          <button type="button" className="btn btn--secondary btn--sm" onClick={() => {
            setError('');
            setAttempt((n) => n + 1);
          }}>重试</button>
        </div>
      ) : <div className="drawer-section__hint" role="status">正在读取其余标记…</div>)}
      {matches.length === 0 && !incomplete && (
        <div className="drawer-empty-inline">
          {total ? '没有符合筛选条件的标记' : '未发现 TODO / FIXME / HACK 标记'}
        </div>
      )}
      <ul className="drawer-todo-list">
        {matches.slice(0, limit).map((todo) => {
          const location = `${todo.file}:${todo.line}`;
          return (
            <li key={location}>
              <button
                type="button"
                className="drawer-todo-row"
                title={`打开 ${location}`}
                onClick={() => onOpenTodo(project.path, todo.file, todo.line)}
              >
                <span className={`tag ${todo.kind === 'FIXME' ? 'tag--fixme' : 'tag--todo'}`}>
                  {todo.kind}
                </span>
                <span className="drawer-todo-row__body">
                  <span className="drawer-todo-row__loc mono" title={location}>{location}</span>
                  <span className="drawer-todo-row__content">{todo.content}</span>
                </span>
                <IconExternal size={12} className="drawer-todo-row__icon" />
              </button>
            </li>
          );
        })}
      </ul>
      {remaining > 0 && (
        <button type="button" className="btn btn--secondary btn--sm drawer-list-more"
          onClick={() => setLimit((n) => n + PAGE_SIZE)}>
          加载更多 · 还剩 {remaining} 条
        </button>
      )}
    </section>
  );
}
