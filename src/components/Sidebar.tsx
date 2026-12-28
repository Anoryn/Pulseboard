import { IconCpu, IconFolder, IconFolderOpen, IconGrid, IconSliders, IconWarning, PulseMark } from '../lib/icons';

export type NavKey = 'overview' | 'roots' | 'rules' | 'ai';

interface SidebarProps {
  active: NavKey;
  onNavigate: (key: NavKey) => void;
  cacheDir: string;
  onReveal: (path: string) => void;
  warnings: string[];
}

const NAV_ITEMS: Array<{ key: NavKey; label: string; icon: typeof IconGrid }> = [
  { key: 'overview', label: '总览', icon: IconGrid },
  { key: 'roots', label: '根目录与忽略', icon: IconFolder },
  { key: 'rules', label: '规则设置', icon: IconSliders },
  { key: 'ai', label: '本地 AI', icon: IconCpu },
];

export function Sidebar({ active, onNavigate, cacheDir, onReveal, warnings }: SidebarProps) {
  return (
    <aside className="sidebar">
      <div className="sidebar__brand">
        <PulseMark size={35} />
        <div className="sidebar__brand-text">
          <div className="sidebar__brand-name">Pulseboard</div>
        </div>
      </div>

      <nav className="sidebar__nav" aria-label="主导航">
        <div className="sidebar__nav-label">工作区</div>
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
            <span>查看扫描与存储提醒</span>
          </button>
        ) : null}
        <div className="sidebar__version"><span /> 本地只读扫描</div>
        <button className="sidebar__cache" type="button" title={cacheDir} onClick={() => onReveal(cacheDir)}>
          <IconFolderOpen size={16} />
          <span className="sidebar__cache-label">数据目录</span>
          <span className="sidebar__cache-path">{cacheDir}</span>
        </button>
      </div>
    </aside>
  );
}
