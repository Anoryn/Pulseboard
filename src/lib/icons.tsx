import type { SVGProps } from 'react';

export type IconProps = SVGProps<SVGSVGElement> & { size?: number };

function BaseIcon({ size = 16, children, ...rest }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...rest}
    >
      {children}
    </svg>
  );
}

export function PulseMark({ size = 34 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 40 40" fill="none" aria-hidden="true">
      <rect x="1" y="1" width="38" height="38" rx="11" fill="var(--primary)" />
      <path
        d="M7 21h5.2l2.6-6.8 4.1 12.6 3-8.2 2 2.4H33"
        stroke="#ffffff"
        strokeWidth="2.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="32.5" cy="20.8" r="1.6" fill="#ffffff" />
    </svg>
  );
}

export const IconGrid = (p: IconProps) => (
  <BaseIcon {...p}>
    <rect x="3.5" y="3.5" width="7" height="7" rx="1.5" />
    <rect x="13.5" y="3.5" width="7" height="7" rx="1.5" />
    <rect x="3.5" y="13.5" width="7" height="7" rx="1.5" />
    <rect x="13.5" y="13.5" width="7" height="7" rx="1.5" />
  </BaseIcon>
);

export const IconFolder = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M3.5 7.5A2 2 0 0 1 5.5 5.5h4l2 2.2h7a2 2 0 0 1 2 2v8.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2V7.5Z" />
  </BaseIcon>
);

export const IconSliders = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M4 7h9m4 0h3M4 17h3m4 0h9" />
    <circle cx="15" cy="7" r="2" />
    <circle cx="9" cy="17" r="2" />
  </BaseIcon>
);

export const IconRefresh = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M20 11a8 8 0 1 0-2.3 5.7" />
    <path d="M20 4.5V11h-6.5" />
  </BaseIcon>
);

export const IconSearch = (p: IconProps) => (
  <BaseIcon {...p}>
    <circle cx="10.8" cy="10.8" r="6.5" />
    <path d="m15.8 15.8 4.2 4.2" />
  </BaseIcon>
);

export const IconCards = (p: IconProps) => (
  <BaseIcon {...p}>
    <rect x="3.5" y="4" width="7" height="6.5" rx="1.3" />
    <rect x="13.5" y="4" width="7" height="6.5" rx="1.3" />
    <rect x="3.5" y="13.5" width="7" height="6.5" rx="1.3" />
    <rect x="13.5" y="13.5" width="7" height="6.5" rx="1.3" />
  </BaseIcon>
);

export const IconList = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M4 6.5h16M4 12h16M4 17.5h16" />
  </BaseIcon>
);

export const IconFolderOpen = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M3.5 8V6.5A2 2 0 0 1 5.5 4.5h4l2 2.2h6.5a2 2 0 0 1 2 2v1.3" />
    <path d="M3.5 9.5h17l-1.8 8.3a2 2 0 0 1-2 1.6H6.2a2 2 0 0 1-2-1.6L3.5 9.5Z" />
  </BaseIcon>
);

export const IconClock = (p: IconProps) => (
  <BaseIcon {...p}>
    <circle cx="12" cy="12" r="8.5" />
    <path d="M12 7.5V12l3 2" />
  </BaseIcon>
);

export const IconCode = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="m8.5 8-4 4 4 4M15.5 8l4 4-4 4M13.5 5.5l-3 13" />
  </BaseIcon>
);

export const IconCheck = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="m5 12.5 4.5 4.5L19 7.5" />
  </BaseIcon>
);

export const IconAlert = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M10.3 4.3 2.9 17.4A1.8 1.8 0 0 0 4.5 20h15a1.8 1.8 0 0 0 1.6-2.6L13.7 4.3a1.9 1.9 0 0 0-3.4 0Z" />
    <path d="M12 9.5v4.2M12 16.8h.01" />
  </BaseIcon>
);

export const IconInfo = (p: IconProps) => (
  <BaseIcon {...p}>
    <circle cx="12" cy="12" r="8.5" />
    <path d="M12 11v5M12 7.8h.01" />
  </BaseIcon>
);

export const IconX = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M6 6l12 12M18 6 6 18" />
  </BaseIcon>
);

export const IconPlus = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M12 5v14M5 12h14" />
  </BaseIcon>
);

export const IconTrash = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M4.5 7h15M9 7V5.2c0-.7.5-1.2 1.2-1.2h3.6c.7 0 1.2.5 1.2 1.2V7M6.5 7l.9 12c.1.8.7 1.4 1.5 1.4h6.2c.8 0 1.4-.6 1.5-1.4l.9-12M10 11v5.5M14 11v5.5" />
  </BaseIcon>
);

export const IconBranch = (p: IconProps) => (
  <BaseIcon {...p}>
    <circle cx="7" cy="5.5" r="2" />
    <circle cx="7" cy="18.5" r="2" />
    <circle cx="17" cy="8.5" r="2" />
    <path d="M7 7.5v9M17 10.5c0 3.5-2.5 4.5-6.5 5" />
  </BaseIcon>
);

export const IconFile = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M13.5 3.5H7a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9l-5.5-5.5Z" />
    <path d="M13.5 3.5V9H19" />
  </BaseIcon>
);

export const IconFlask = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M9 3.5h6M10 3.5v5.2L5.6 17a2 2 0 0 0 1.7 3h9.4a2 2 0 0 0 1.7-3L14 8.7V3.5" />
    <path d="M7.5 14.5h9" />
  </BaseIcon>
);

export const IconSpark = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="m12 3 1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3Z" />
    <path d="M18.5 16.5 19.2 18.8 21.5 19.5 19.2 20.2 18.5 22.5 17.8 20.2 15.5 19.5 17.8 18.8 18.5 16.5Z" />
  </BaseIcon>
);

export const IconArrowRight = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M4.5 12h14M13 6.5 18.5 12 13 17.5" />
  </BaseIcon>
);

export const IconChevronDown = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="m6 9 6 6 6-6" />
  </BaseIcon>
);

export const IconExternal = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M13.5 5H19v5.5M19 5l-8.5 8.5" />
    <path d="M18 14v4a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18V7.5A1.5 1.5 0 0 1 5.5 6h4" />
  </BaseIcon>
);

export const IconWarning = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M10.6 4.3 3 17.6A1.9 1.9 0 0 0 4.6 20.5h14.8a1.9 1.9 0 0 0 1.6-2.9L13.4 4.3a1.6 1.6 0 0 0-2.8 0Z" />
    <path d="M12 9.5v4.3M12 17h.01" />
  </BaseIcon>
);

export const IconBox = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="m12 3.5 8 4.5v8l-8 4.5-8-4.5V8l8-4.5Z" />
    <path d="M4 8l8 4.5L20 8M12 12.5v8" />
  </BaseIcon>
);

export const IconCpu = (p: IconProps) => (
  <BaseIcon {...p}>
    <rect x="6.5" y="6.5" width="11" height="11" rx="2" />
    <rect x="9.5" y="9.5" width="5" height="5" rx="1" />
    <path d="M9 3v3.5M15 3v3.5M9 17.5V21M15 17.5V21M3 9h3.5M3 15h3.5M17.5 9H21M17.5 15H21" />
  </BaseIcon>
);

export const IconPlay = (p: IconProps) => (
  <BaseIcon {...p}>
    <path d="M8 5.5 18.5 12 8 18.5V5.5Z" />
  </BaseIcon>
);

export const IconStop = (p: IconProps) => (
  <BaseIcon {...p}>
    <rect x="6" y="6" width="12" height="12" rx="2" />
  </BaseIcon>
);

// A lightweight local illustration for the first-run view.
export function FolderArt() {
  return (
    <svg className="folder-art" viewBox="0 0 260 164" fill="none" aria-hidden="true">
      <defs>
        <linearGradient id="folder-front" x1="127" y1="77" x2="138" y2="140" gradientUnits="userSpaceOnUse">
          <stop stopColor="#37a797" />
          <stop offset="1" stopColor="#137c71" />
        </linearGradient>
        <pattern id="folder-dots" width="13" height="13" patternUnits="userSpaceOnUse">
          <circle cx="2" cy="2" r="1" fill="#bddbd5" />
        </pattern>
      </defs>
      <rect x="3" y="7" width="254" height="144" rx="72" fill="url(#folder-dots)" />
      <ellipse cx="130" cy="140" rx="86" ry="6" fill="#e2eeec" />
      <path d="M59 57q0-9 9-9h35l13 13h69q9 0 9 9v58q0 10-10 10H69q-10 0-10-10Z" fill="#195953" />
      <g transform="rotate(-10 121 71)">
        <rect x="75" y="29" width="90" height="89" rx="7" fill="#d9efe9" stroke="#78b9ab" />
        <path d="m89 48-6 6 6 6m11-12 6 6-6 6m-3-15-5 18" stroke="#237b6f" strokeWidth="2.5" strokeLinecap="round" />
      </g>
      <g transform="rotate(8 148 76)">
        <rect x="113" y="25" width="68" height="85" rx="7" fill="#fff" stroke="#a7c5c0" />
        <path d="M125 41h20m-20 10h42m-42 9h32" stroke="#9ccbc0" strokeWidth="4" strokeLinecap="round" />
      </g>
      <path d="M68 87q1-9 10-9h116q10 0 8 10l-8 41q-2 10-11 10H69q-10 0-9-10Z" fill="url(#folder-front)" />
      <path d="M106 109h12l5-12 7 23 6-15 4 4h15" stroke="#fff" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" />
      <path d="M213 49h12m-6-6v12M40 86h10m-5-5v10" stroke="#53998f" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}
