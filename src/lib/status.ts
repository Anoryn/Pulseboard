import type { DashboardProject, ProjectStatus, RuleConfig, StructureInfo } from './api';

export const STATUS_META: Record<
  ProjectStatus,
  { label: string; className: string; description: string }
> = {
  attention: {
    label: '该关注',
    className: 'status-attention',
    description: '存在待处理风险，建议优先查看',
  },
  active: {
    label: '活跃中',
    className: 'status-active',
    description: '近期有持续提交或文件改动',
  },
  stalled: {
    label: '已搁置',
    className: 'status-stalled',
    description: '长时间没有活动记录',
  },
};

export function statusMeta(status: ProjectStatus) {
  return STATUS_META[status] ?? STATUS_META.stalled;
}

/** Only show checks not already covered by the visible status reason. */
export function projectHints({ project, assessment }: DashboardProject, rules: RuleConfig) {
  const reason = assessment.reasons[0] ?? '';
  return {
    missingReadme: rules.check_readme && !project.structure.has_readme && !reason.includes('README'),
    missingTests: rules.check_tests && !project.structure.has_tests && !reason.includes('测试'),
  };
}

/** Prefer the main language and a framework, then fill unused slots without duplicates. */
export function projectTags({ languages, tech_stack }: StructureInfo, limit: number) {
  const seen = new Set<string>();
  const labels: { name: string; type: 'language' | 'tech' }[] = [];
  const add = (name: string, type: 'language' | 'tech') => {
    const key = name.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      labels.push({ name, type });
    }
  };
  if (languages.length) add(languages[0], 'language');
  for (const name of tech_stack) add(name, 'tech');
  for (const name of languages) add(name, 'language');
  return {
    labels: labels.slice(0, limit),
    hiddenCount: Math.max(0, labels.length - limit),
    title: labels.map((label) => label.name).join(' · '),
  };
}
