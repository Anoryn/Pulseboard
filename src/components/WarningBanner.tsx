import { IconWarning, IconX } from '../lib/icons';

interface WarningBannerProps {
  warnings: string[];
  onDismiss: () => void;
}

export function WarningBanner({ warnings, onDismiss }: WarningBannerProps) {
  if (warnings.length === 0) return null;
  return (
    <div className="warning-banner" role="alert">
      <span className="warning-banner__icon">
        <IconWarning size={18} />
      </span>
      <div className="warning-banner__content">
        <strong>便携数据目录提醒</strong>
        {warnings.map((warning, index) => (
          <p key={`${warning}-${index}`}>{warning}</p>
        ))}
      </div>
      <button type="button" className="icon-btn" onClick={onDismiss} title="关闭横幅（设置页仍会保留提示）" aria-label="关闭警告横幅">
        <IconX size={16} />
      </button>
    </div>
  );
}
