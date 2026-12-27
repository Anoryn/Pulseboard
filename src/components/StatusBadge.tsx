import type { ProjectStatus } from '../lib/api';
import { statusMeta } from '../lib/status';

interface StatusBadgeProps {
  status: ProjectStatus;
  label?: string;
  size?: 'sm' | 'md';
}

export function StatusBadge({ status, label, size = 'sm' }: StatusBadgeProps) {
  const meta = statusMeta(status);
  return (
    <span className={`status-badge ${meta.className} status-badge--${size}`}>
      <span className="status-badge__dot" />
      {label ?? meta.label}
    </span>
  );
}
