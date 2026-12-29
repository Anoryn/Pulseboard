/** 后端时间戳统一为 Unix 秒；此函数转换为毫秒。 */
export function unixSecondsToMs(seconds: number | null | undefined): number | null {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds <= 0) {
    return null;
  }
  const ms = seconds * 1000;
  // 超界时间戳会产生 Invalid Date，统一按空值处理
  return Number.isFinite(new Date(ms).getTime()) ? ms : null;
}

export function formatRelativeTime(
  seconds: number | null | undefined,
  nowMs: number = Date.now(),
): string {
  const ms = unixSecondsToMs(seconds);
  if (ms === null) return '暂无记录';

  const diffSec = Math.round((nowMs - ms) / 1000);
  if (diffSec < 0) return '刚刚';
  if (diffSec < 45) return '刚刚';
  if (diffSec < 3600) return `${Math.max(1, Math.floor(diffSec / 60))} 分钟前`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)} 小时前`;

  const days = Math.floor(diffSec / 86400);
  if (days < 30) return `${days} 天前`;
  if (days < 365) return `${Math.floor(days / 30)} 个月前`;
  return `${Math.floor(days / 365)} 年前`;
}

export function formatExactTime(seconds: number | null | undefined): string {
  const ms = unixSecondsToMs(seconds);
  if (ms === null) return '暂无记录';
  const date = new Date(ms);
  const pad = (n: number): string => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

const numberFormat = new Intl.NumberFormat('zh-CN');

export function formatNumber(value: number): string {
  if (!Number.isFinite(value)) return '—';
  return numberFormat.format(value);
}

/** Show the project and its parent without the drive, network share or user profile. */
export function projectLocation(path: string): string {
  const parts = path.replace(/\\/g, '/')
    .replace(/^\/\/[^/]+\/[^/]+\/?/, '')
    .replace(/^[a-z]:\//i, '')
    .replace(/^Users\/[^/]+\//i, '')
    .split('/').filter(Boolean);
  return parts.slice(-2).join(' / ') || '打开项目目录';
}

export function formatInterval(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '未启用';
  if (seconds % 3600 === 0) return `每 ${seconds / 3600} 小时`;
  if (seconds % 60 === 0) return `每 ${seconds / 60} 分钟`;
  return `每 ${seconds} 秒`;
}

export function formatShortHash(hash: string | null | undefined): string {
  if (!hash) return '—';
  return hash.length > 8 ? hash.slice(0, 7) : hash;
}

/** 去掉 Windows 路径的尾部反斜杠（盘符根路径除外）。 */
export function normalizeInputPath(raw: string): string {
  const trimmed = raw.trim().replace(/^["']|["']$/g, '').replace(/\//g, '\\');
  return trimmed.replace(/\\+$/, (slash) => (trimmed.length <= 3 ? slash : ''));
}
