import type { ScanProgress as Progress } from '../lib/api';
import { formatNumber } from '../lib/format';

export function ScanProgress({ progress }: { progress: Progress | null }) {
  const total = progress?.total ?? 0;
  const current = progress?.current ?? 0;
  const ratio = total ? Math.max(0, Math.min(1, current / total)) : 0;
  return (
    <div className="scan-meta scan-progress" role="status" title={progress?.message}>
      <span className="scan-progress__track">
        {total ? (
          <span className="scan-progress__bar" style={{ transform: `scaleX(${ratio})` }} />
        ) : <span className="scan-progress__bar scan-progress__bar--indeterminate" />}
      </span>
      {total ? (
        <span className="num">{progress?.phase === 'persist' ? '正在保存' : '正在扫描'} {formatNumber(current)} / {formatNumber(total)}</span>
      ) : <span>正在查找项目…</span>}
    </div>
  );
}
