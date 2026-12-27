import type { ScanProgress as ScanProgressPayload } from '../lib/api';
import { formatNumber } from '../lib/format';

interface ScanProgressProps {
  scanning: boolean;
  progress: ScanProgressPayload | null;
}

export function ScanProgress({ scanning, progress }: ScanProgressProps) {
  if (!scanning) return null;

  const hasTotal = progress !== null && progress.total > 0;
  const percent = hasTotal
    ? Math.max(0, Math.min(100, Math.round((progress.current / progress.total) * 100)))
    : 0;

  return (
    <div className="scan-progress" role="status" aria-live="polite">
      <div className="scan-progress__head">
        <span className="scan-progress__title">
          <span className="spinner spinner--sm" />
          正在扫描项目
          {progress?.phase ? <span className="scan-progress__phase">{progress.phase}</span> : null}
        </span>
        <span className="scan-progress__meta num">
          {progress?.message ? <span className="scan-progress__message">{progress.message}</span> : null}
          {hasTotal ? (
            <span className="scan-progress__count">
              {formatNumber(progress.current)} / {formatNumber(progress.total)}
            </span>
          ) : null}
        </span>
      </div>
      <div className="scan-progress__track">
        <div
          className={`scan-progress__bar ${hasTotal ? '' : 'scan-progress__bar--indeterminate'}`}
          style={hasTotal ? { width: `${percent}%` } : undefined}
        />
      </div>
    </div>
  );
}
