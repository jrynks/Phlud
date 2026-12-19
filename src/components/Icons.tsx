import type { SVGProps } from "react";

type IconProps = SVGProps<SVGSVGElement> & { size?: number };

function IconBase({
  size = 16,
  children,
  ...props
}: IconProps & { children: React.ReactNode }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...props}
    >
      {children}
    </svg>
  );
}

/** Compass / Search navigation */
export function CompassIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="9.25" />
      <polygon points="15.8 8.2 13.7 13.7 8.2 15.8 10.3 10.3 15.8 8.2" />
    </IconBase>
  );
}

/** Spyglass / Search input */
export function SearchIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="11" cy="11" r="7.5" />
      <path d="m20.5 20.5-4.35-4.35" />
    </IconBase>
  );
}

/** Treasure Bookmark / Saved */
export function BookmarkIcon({ filled, ...props }: IconProps & { filled?: boolean }) {
  return (
    <IconBase {...props} fill={filled ? "currentColor" : "none"}>
      <path d="M6.5 4.5h11a1 1 0 0 1 1 1v15l-6.5-4-6.5 4v-15a1 1 0 0 1 1-1Z" />
    </IconBase>
  );
}

/** Star / Favorite */
export function StarIcon({ filled, ...props }: IconProps & { filled?: boolean }) {
  return (
    <IconBase {...props} fill={filled ? "currentColor" : "none"}>
      <polygon points="12 2.75 14.9 8.65 21.4 9.6 16.7 14.2 17.8 20.65 12 17.6 6.2 20.65 7.3 14.2 2.6 9.6 9.1 8.65 12 2.75" />
    </IconBase>
  );
}

/** Anchor / Downloads navigation */
export function AnchorIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="5.5" r="2.25" />
      <path d="M12 7.75V20.5" />
      <path d="M8.5 11h7" />
      <path d="M5 13.5a7 7 0 0 0 14 0" />
      <path d="m3.75 15 1.25-1.5 1.5 1.25" />
      <path d="m20.25 15-1.25-1.5-1.5 1.25" />
    </IconBase>
  );
}

/** Ship's Helm / Settings navigation */
export function HelmIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="6.25" />
      <circle cx="12" cy="12" r="2" />
      <path d="M12 2.5v3.25" />
      <path d="M12 18.25v3.25" />
      <path d="M2.5 12h3.25" />
      <path d="M18.25 12h3.25" />
      <path d="m5.28 5.28 2.3 2.3" />
      <path d="m16.42 16.42 2.3 2.3" />
      <path d="m18.72 5.28-2.3 2.3" />
      <path d="m7.58 16.42-2.3 2.3" />
    </IconBase>
  );
}

/** Download arrow */
export function DownloadIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 3.5v11.5" />
      <path d="m7.5 10.75 4.5 4.5 4.5-4.5" />
      <path d="M4.5 18.5v1a1 1 0 0 0 1 1h13a1 1 0 0 0 1-1v-1" />
    </IconBase>
  );
}

/** Upload arrow */
export function UploadIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 16.5V5" />
      <path d="m7.5 9.25 4.5-4.5 4.5 4.5" />
      <path d="M4.5 19.5h15" />
    </IconBase>
  );
}

/** Flame / Today's hottest */
export function FlameIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 3c.5 3.2-2.2 4.8-2.2 7.5a2.2 2.2 0 0 0 4.4 0c0-.9-.4-1.8-.9-2.5 2.7 1.2 4.7 3.9 4.7 7a6 6 0 1 1-12 0c0-4.2 3.1-7.4 6-12Z" />
    </IconBase>
  );
}

/** Trending / This week */
export function TrendIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="m3.5 16.5 5.5-5.5 4 4 7.5-7.5" />
      <path d="M15.5 7.5h5v5" />
    </IconBase>
  );
}

/** Calendar / This month */
export function CalendarIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <rect x="3.5" y="5" width="17" height="15.5" rx="2.5" />
      <path d="M8 3v4" />
      <path d="M16 3v4" />
      <path d="M3.5 10h17" />
    </IconBase>
  );
}

/** Spark / Clock / Newest */
export function ClockIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3.2 2" />
    </IconBase>
  );
}

/** Magnet / Copy magnet */
export function MagnetIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M6.5 4.5v7.5a5.5 5.5 0 0 0 11 0V4.5" />
      <path d="M4.5 4.5h4.5v3H4.5z" />
      <path d="M15 4.5h4.5v3H15z" />
    </IconBase>
  );
}

/** Copy */
export function CopyIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
    </IconBase>
  );
}

/** Shield check / Verified */
export function VerifiedIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 3 4.5 6v5.5c0 4.8 3.2 8.2 7.5 9.5 4.3-1.3 7.5-4.7 7.5-9.5V6L12 3Z" />
      <path d="m9 12 2 2 4-4" />
    </IconBase>
  );
}

/** Folder */
export function FolderIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 6.5a2 2 0 0 1 2-2h4.2l2 2.2h6.8a2 2 0 0 1 2 2v8.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2v-11Z" />
    </IconBase>
  );
}

/** Globe / Network */
export function GlobeIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="9" />
      <path d="M3.5 9h17" />
      <path d="M3.5 15h17" />
      <path d="M12 3a13 13 0 0 0 0 18" />
      <path d="M12 3a13 13 0 0 1 0 18" />
    </IconBase>
  );
}

/** Pause */
export function PauseIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <rect x="6.5" y="5" width="3.5" height="14" rx="1" />
      <rect x="14" y="5" width="3.5" height="14" rx="1" />
    </IconBase>
  );
}

/** Play / Resume */
export function PlayIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <polygon points="7 5 19 12 7 19 7 5" />
    </IconBase>
  );
}

/** Trash / Delete */
export function TrashIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M4.5 7h15" />
      <path d="M9.5 4h5" />
      <path d="M6.5 7l1 12.5a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5L17.5 7" />
      <path d="M10 11v6" />
      <path d="M14 11v6" />
    </IconBase>
  );
}

/** Close / X */
export function CloseIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="m6 6 12 12" />
      <path d="M18 6 6 18" />
    </IconBase>
  );
}

/** Plus */
export function PlusIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M12 5v14" />
      <path d="M5 12h14" />
    </IconBase>
  );
}

/** Sun (Light theme) */
export function SunIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2.5v2" />
      <path d="M12 19.5v2" />
      <path d="M2.5 12h2" />
      <path d="M19.5 12h2" />
      <path d="m5.2 5.2 1.4 1.4" />
      <path d="m17.4 17.4 1.4 1.4" />
      <path d="m18.8 5.2-1.4 1.4" />
      <path d="m6.6 17.4-1.4 1.4" />
    </IconBase>
  );
}

/** Moon (Dark theme) */
export function MoonIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M20 14.5A8.5 8.5 0 1 1 9.5 4a6.75 6.75 0 0 0 10.5 10.5Z" />
    </IconBase>
  );
}

/** Sliders / Filter */
export function FilterIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M4 6h16" />
      <path d="M7 12h10" />
      <path d="M10 18h4" />
    </IconBase>
  );
}

/** Tag */
export function TagIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M3.5 11.5V5a1.5 1.5 0 0 1 1.5-1.5h6.5L20 12l-8 8-8.5-8.5Z" />
      <circle cx="8" cy="8" r="1.25" fill="currentColor" stroke="none" />
    </IconBase>
  );
}

/** Spinner */
export function SpinnerIcon(props: IconProps) {
  return (
    <IconBase {...props} className={`spin ${props.className ?? ""}`}>
      <path d="M21 12a9 9 0 1 1-6.2-8.56" />
    </IconBase>
  );
}

/** External Link */
export function ExternalIcon(props: IconProps) {
  return (
    <IconBase {...props}>
      <path d="M14 4.5h5.5V10" />
      <path d="M19.5 4.5 11 13" />
      <path d="M18 14v4a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18V7.5A1.5 1.5 0 0 1 5.5 6h4" />
    </IconBase>
  );
}

/** Decorative subtle Compass Rose SVG for background watermarks */
export function CompassRoseWatermark(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 200 200" fill="none" aria-hidden="true" {...props}>
      <circle cx="100" cy="100" r="88" stroke="currentColor" strokeWidth="0.75" strokeDasharray="3 4" />
      <circle cx="100" cy="100" r="68" stroke="currentColor" strokeWidth="0.6" />
      <circle cx="100" cy="100" r="14" stroke="currentColor" strokeWidth="0.9" />
      <path d="M100 6 L112 88 L100 100 L88 88 Z" fill="currentColor" fillOpacity="0.28" stroke="currentColor" strokeWidth="0.7" />
      <path d="M100 194 L112 112 L100 100 L88 112 Z" stroke="currentColor" strokeWidth="0.7" />
      <path d="M194 100 L112 112 L100 100 L112 88 Z" stroke="currentColor" strokeWidth="0.7" />
      <path d="M6 100 L88 112 L100 100 L88 88 Z" stroke="currentColor" strokeWidth="0.7" />
      <path d="M164 36 L110 90 L100 100 L90 90 Z" stroke="currentColor" strokeWidth="0.5" opacity="0.6" />
      <path d="M36 36 L90 90 L100 100 L90 110 Z" stroke="currentColor" strokeWidth="0.5" opacity="0.6" />
      <path d="M164 164 L110 110 L100 100 L110 90 Z" stroke="currentColor" strokeWidth="0.5" opacity="0.6" />
      <path d="M36 164 L90 110 L100 100 L110 110 Z" stroke="currentColor" strokeWidth="0.5" opacity="0.6" />
    </svg>
  );
}
