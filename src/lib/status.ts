import type { ProjectStatus } from './api';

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
