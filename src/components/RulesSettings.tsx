import { useEffect, useState } from 'react';
import type { RuleConfig } from '../lib/api';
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

export function RulesSettings({ rules, onSaveRules }: RulesSettingsProps) {
  const [draft, setDraft] = useState<RulesDraft>(() => toDraft(rules));
  const rulesSignature = JSON.stringify(rules);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft(toDraft(rules));
    // 仅后端规则值实际变化时同步，避免后台扫描覆盖未保存输入
  }, [rulesSignature]);

  const setNumber = (key: 'stale_days' | 'attention_stale_days' | 'todo_threshold', value: string) => {
    setDraft((prev) => ({ ...prev, [key]: value }));
  };

  const save = async () => {
    const raw = [draft.stale_days, draft.attention_stale_days, draft.todo_threshold];
    const values = raw.map((item) => Number(item.trim()));
    if (
      raw.some((item) => item.trim() === '') ||
      values.some((value) => !Number.isInteger(value) || value < 1 || value > 3650)
    ) {
      setError('天数与 TODO 阈值需为 1 ~ 3650 之间的整数');
      return;
    }
    if (values[1] > values[0]) {
      setError('议题升级天数不能超过停滞天数');
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await onSaveRules({
        stale_days: values[0],
        attention_stale_days: values[1],
        todo_threshold: values[2],
        check_readme: draft.check_readme,
        check_tests: draft.check_tests,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : '保存规则失败');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="page">
      <header className="page-header">
        <div className="page-header__text">
          <h1 className="page-title">规则设置</h1>
          <p className="page-subtitle">调整项目状态判定阈值，保存后即可重新评估所有项目</p>
        </div>
      </header>

      {error ? (
        <div className="inline-error" role="alert">
          <IconAlert size={15} /> <span>{error}</span>
        </div>
      ) : null}

      <section className="settings-card settings-card--narrow">
        <div className="settings-card__head">
          <div>
            <h2 className="settings-card__title">判定阈值</h2>
            <p className="settings-card__desc">
              规则仅影响评估与排序，不会修改项目目录中的任何文件。
            </p>
          </div>
          <span className="settings-card__icon">
            <IconSliders size={17} />
          </span>
        </div>

        <div className="rule-fields">
          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-stale-days">停滞天数（已搁置）</label>
              <p>无提交、无文件改动达到该天数，且没有待处理事项时判定为「已搁置」。</p>
            </div>
            <div className="number-input-wrap">
              <input
                id="rule-stale-days"
                className="text-input num"
                type="number"
                min={1}
                max={3650}
                value={draft.stale_days}
                onChange={(event) => setNumber('stale_days', event.target.value)}
              />
              <span className="number-input-wrap__unit">天</span>
            </div>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-attention-stale-days">议题升级天数（该关注）</label>
              <p>停滞达到该天数，且仍有待办标记或 Git 暂存记录（stash）时，标为「该关注」。</p>
            </div>
            <div className="number-input-wrap">
              <input
                id="rule-attention-stale-days"
                className="text-input num"
                type="number"
                min={1}
                max={3650}
                value={draft.attention_stale_days}
                onChange={(event) => setNumber('attention_stale_days', event.target.value)}
              />
              <span className="number-input-wrap__unit">天</span>
            </div>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-todo-threshold">TODO 数量阈值</label>
              <p>TODO / FIXME / HACK 条数达到或超过该值时触发「该关注」。</p>
            </div>
            <div className="number-input-wrap">
              <input
                id="rule-todo-threshold"
                className="text-input num"
                type="number"
                min={1}
                max={3650}
                value={draft.todo_threshold}
                onChange={(event) => setNumber('todo_threshold', event.target.value)}
              />
              <span className="number-input-wrap__unit">条</span>
            </div>
          </div>

          <div className="rule-field">
            <div className="rule-field__info">
              <label htmlFor="rule-check-readme">检查 README 文档</label>
              <p>发现项目缺少 README 时给出提示，并在满足条件时计入关注理由。</p>
            </div>
            <button
              id="rule-check-readme"
              type="button"
              role="switch"
              aria-checked={draft.check_readme}
              className={`toggle-switch ${draft.check_readme ? 'toggle-switch--on' : ''}`}
              onClick={() => setDraft((prev) => ({ ...prev, check_readme: !prev.check_readme }))}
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
              <p>未检测到常见测试目录或测试文件时给出提示并计入关注理由。</p>
            </div>
            <button
              id="rule-check-tests"
              type="button"
              role="switch"
              aria-checked={draft.check_tests}
              className={`toggle-switch ${draft.check_tests ? 'toggle-switch--on' : ''}`}
              onClick={() => setDraft((prev) => ({ ...prev, check_tests: !prev.check_tests }))}
            >
              <span className="toggle-switch__track">
                <span className="toggle-switch__thumb" />
              </span>
              <span>{draft.check_tests ? '已开启' : '已关闭'}</span>
            </button>
          </div>
        </div>

        <div className="settings-card__footer">
          <button type="button" className="btn btn--primary" onClick={() => void save()} disabled={saving}>
            <IconCheck size={15} /> {saving ? '保存中…' : '保存规则'}
          </button>
          <span className="settings-footnote">
            保存后自动重新评估 · 也可直接编辑 <code>cache\rules.json</code>
          </span>
        </div>
      </section>
    </div>
  );
}
