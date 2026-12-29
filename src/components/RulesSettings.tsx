import { useState } from 'react';
import { errorMessage, MAX_PROJECT_TODOS, type RuleConfig } from '../lib/api';
import { IconAlert, IconCheck, IconSliders } from '../lib/icons';

interface RulesSettingsProps {
  rules: RuleConfig;
  onSaveRules: (rules: RuleConfig) => Promise<void>;
}

interface RulesDraft {
  stale_days: string;
  attention_stale_days: string;
  todo_threshold: string;
  check_readme: boolean;
  check_tests: boolean;
}

function toDraft(rules: RuleConfig): RulesDraft {
  return {
    stale_days: String(rules.stale_days),
    attention_stale_days: String(rules.attention_stale_days),
    todo_threshold: String(rules.todo_threshold),
    check_readme: rules.check_readme,
    check_tests: rules.check_tests,
  };
}

function inRange(value: number, max: number) {
  return Number.isInteger(value) && value >= 1 && value <= max;
}

export function RulesSettings({ rules, onSaveRules }: RulesSettingsProps) {
  // Keep edits across navigation while accepting refreshed values for untouched fields.
  const [changes, setChanges] = useState<Partial<RulesDraft>>({});
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const initial = toDraft(rules);
  const draft = { ...initial, ...changes };
  const next: RuleConfig = {
    ...draft,
    stale_days: Number(draft.stale_days),
    attention_stale_days: Number(draft.attention_stale_days),
    todo_threshold: Number(draft.todo_threshold),
  };
  const dirty = (Object.keys(next) as Array<keyof RuleConfig>).some((key) => next[key] !== rules[key]);
  const staleError = !inRange(next.stale_days, 3650);
  const attentionError = !inRange(next.attention_stale_days, 3650)
    ? '请输入 1 到 3650 之间的整数。'
    : !staleError && next.attention_stale_days > next.stale_days
      ? '关注提醒天数不能超过搁置天数。' : null;
  const legacyThreshold = next.todo_threshold === rules.todo_threshold && rules.todo_threshold > MAX_PROJECT_TODOS;
  const todoError = !legacyThreshold && !inRange(next.todo_threshold, MAX_PROJECT_TODOS);
  const canSave = dirty && !saving && !staleError && !attentionError && !todoError;

  const update = <K extends keyof RulesDraft>(key: K, value: RulesDraft[K]) => {
    setError(null);
    setChanges((prev) => {
      const edits = { ...prev };
      if (value === initial[key]) delete edits[key];
      else edits[key] = value;
      return edits;
    });
  };

  const save = async () => {
    if (!canSave) return;
    setSaving(true);
    setError(null);
    try {
      await onSaveRules(next);
      setChanges({});
    } catch (err) {
      setError(errorMessage(err, '保存规则失败'));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">规则设置</h1>
          <p className="page-subtitle">按项目活动和待办数量调整状态提醒。</p>
        </div>
      </header>

      <section className="settings-card">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">提醒条件</h2>
            <p className="settings-card__desc">保存后自动更新项目状态和排序。</p>
          </div>
          <span className="settings-card__icon">
            <IconSliders size={17} />
          </span>
        </div>

        <fieldset className="settings-fields" disabled={saving} aria-label="提醒条件">
          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-stale-days">搁置天数</label>
              <p>无活动达到该天数，且没有待处理事项时标为「已搁置」。</p>
              {staleError && (
                <div id="stale-error" className="inline-error" role="alert">请输入 1 到 3650 之间的整数。</div>
              )}
            </div>
            <div className="number-input-wrap">
              <input
                id="rule-stale-days"
                className="text-input num"
                type="number"
                min={1}
                max={3650}
                value={draft.stale_days}
                aria-invalid={staleError}
                aria-describedby={staleError ? 'stale-error' : undefined}
                onChange={(event) => update('stale_days', event.target.value)}
              />
              <span className="number-input-wrap__unit">天</span>
            </div>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-attention-stale-days">关注提醒天数</label>
              <p>无活动达到该天数，仍有待办或 Git 储藏时标为「该关注」。</p>
              {attentionError && (
                <div id="attention-error" className="inline-error" role="alert">{attentionError}</div>
              )}
            </div>
            <div className="number-input-wrap">
              <input
                id="rule-attention-stale-days"
                className="text-input num"
                type="number"
                min={1}
                max={3650}
                value={draft.attention_stale_days}
                aria-invalid={!!attentionError}
                aria-describedby={attentionError ? 'attention-error' : undefined}
                onChange={(event) => update('attention_stale_days', event.target.value)}
              />
              <span className="number-input-wrap__unit">天</span>
            </div>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-todo-threshold">待办提醒数量</label>
              <p id="todo-hint">待办达到该数量时标为「该关注」。每个项目最多采集 {MAX_PROJECT_TODOS} 条。</p>
              {legacyThreshold && (
                <div id="todo-warning" className="settings-warning" role="status">
                  <IconAlert size={15} /> 当前数量超过采集上限，无法触发此提醒。仍可保存其他规则。
                </div>
              )}
              {todoError && (
                <div id="todo-error" className="inline-error" role="alert">
                  请输入 1 到 {MAX_PROJECT_TODOS} 之间的整数。
                </div>
              )}
            </div>
            <div className="number-input-wrap">
              <input
                id="rule-todo-threshold"
                className="text-input num"
                type="number"
                min={1}
                max={legacyThreshold ? rules.todo_threshold : MAX_PROJECT_TODOS}
                value={draft.todo_threshold}
                aria-invalid={todoError}
                aria-describedby={todoError ? 'todo-error' : legacyThreshold ? 'todo-hint todo-warning' : 'todo-hint'}
                onChange={(event) => update('todo_threshold', event.target.value)}
              />
              <span className="number-input-wrap__unit">条</span>
            </div>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-check-readme">检查 README 文档</label>
              <p>缺少 README 时标为「该关注」。</p>
            </div>
            <button
              id="rule-check-readme"
              type="button"
              role="switch"
              aria-checked={draft.check_readme}
              className={`toggle-switch ${draft.check_readme ? 'toggle-switch--on' : ''}`}
              onClick={() => update('check_readme', !draft.check_readme)}
            >
              <span className="toggle-switch__track">
                <span className="toggle-switch__thumb" />
              </span>
              <span>{draft.check_readme ? '已开启' : '已关闭'}</span>
            </button>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-check-tests">检查测试文件</label>
              <p>未检测到测试目录或文件时标为「该关注」。</p>
            </div>
            <button
              id="rule-check-tests"
              type="button"
              role="switch"
              aria-checked={draft.check_tests}
              className={`toggle-switch ${draft.check_tests ? 'toggle-switch--on' : ''}`}
              onClick={() => update('check_tests', !draft.check_tests)}
            >
              <span className="toggle-switch__track">
                <span className="toggle-switch__thumb" />
              </span>
              <span>{draft.check_tests ? '已开启' : '已关闭'}</span>
            </button>
          </div>
        </fieldset>

        <div className="settings-card__footer">
          <button type="button" className="btn btn--primary" onClick={() => void save()} disabled={!canSave}>
            <IconCheck size={15} /> {saving ? '保存中…' : '保存规则'}
          </button>
          {error ? (
            <div className="inline-error" role="alert">
              <IconAlert size={15} /> <span>{error}</span>
            </div>
          ) : dirty && !saving && <span className="settings-footnote">有未保存的修改</span>}
        </div>
      </section>
    </div>
  );
}
