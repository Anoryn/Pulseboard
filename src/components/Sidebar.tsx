import { IconCpu, IconFolder, IconGrid, IconSliders, IconWarning, PulseMark } from '../lib/icons';

export type NavKey = 'overview' | 'roots' | 'rules' | 'ai';

interface SidebarProps {
  active: NavKey;
  onNavigate: (key: NavKey) => void;
  cacheDir: string;
  warnings: string[];
}

const NAV_ITEMS: Array<{ key: NavKey; label: string; icon: typeof IconGrid }> = [
  { key: 'overview', label: '总览', icon: IconGrid },
  { key: 'roots', label: '根目录与忽略', icon: IconFolder },
  { key: 'rules', label: '规则设置', icon: IconSliders },
  { key: 'ai', label: '本地 AI', icon: IconCpu },
];

export function Sidebar({ active, onNavigate, cacheDir, warnings }: SidebarProps) {
  return (
    <aside className="sidebar">
      <div className="sidebar__brand">
        <PulseMark size={36} />
        <div className="sidebar__brand-text">
          <div className="sidebar__brand-name">Pulseboard</div>
          <div className="sidebar__brand-sub">本地优先 · 零录入</div>
        </div>
      </div>

      <nav className="sidebar__nav" aria-label="主导航">
        <div className="sidebar__nav-label">工作台</div>
        {NAV_ITEMS.map(({ key, label, icon: Icon }) => (
          <button
            key={key}
            type="button"
            className={`nav-item ${active === key ? 'nav-item--active' : ''}`}
            onClick={() => onNavigate(key)}
            aria-current={active === key ? 'page' : undefined}
          >
            <Icon size={17} />
            <span>{label}</span>
          </button>
        ))}
      </nav>

      <div className="sidebar__footer">
        {warnings.length > 0 ? (
          <button
            type="button"
            className="sidebar__warning"
            onClick={() => onNavigate('roots')}
            title={warnings.join('\n')}
          >
            <IconWarning size={15} />
            <span>检测到存储位置警告，点此查看</span>
          </button>
        ) : null}
        <div className="sidebar__cache">
          <div className="sidebar__cache-label">便携数据目录</div>
          <div className="sidebar__cache-path" title={cacheDir || '—'}>
            {cacheDir || '—'}
          </div>
          <div className="sidebar__cache-hint">随程序目录拷走即可迁移</div>
        </div>
        <div className="sidebar__version">M2 · 只读采集</div>
      </div>
    </aside>
  );
}
