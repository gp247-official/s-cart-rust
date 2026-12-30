/**
 * Icons of the admin kit (ADR-admin-shell-grouped-navigation): line drawings of our own on a 24 × 24 grid, looked up by the
 * name a menu entry declares. An unknown name — a plugin may declare any — gets the general drawing, never a gap.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-grouped-navigation
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-grouped-navigation
 * @aidlc-adr ADR-admin-shell-grouped-navigation
 */

/** Path of each drawing; the ends and corners of a line are round. */
const DRAWINGS = {
    alert: 'M12 4 3 20h18L12 4Zm0 6v5m0 2.5v.1',
    badge: 'M5 5h14v15H5zM9 5V3h6v2M12 13a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm-3.5 4c.6-1.7 2-2.5 3.5-2.5s2.9.8 3.5 2.5',
    banknote: 'M3 7h18v11H3zM12 15a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5ZM6 10v.1M18 15v.1',
    bell: 'M6 17V11a6 6 0 0 1 12 0v6l1.5 2h-15L6 17Zm4 4.5h4',
    box: 'M4 8.5 12 4l8 4.5v8L12 21l-8-4.5v-8Zm0 0 8 4.5 8-4.5M12 13v8',
    chart: 'M4 4v16h16M8.5 16v-5M13 16V7.5M17.5 16v-3',
    check: 'm5 12.5 4.5 4.5L19 7.5',
    'chevron-down': 'm6 9.5 6 6 6-6',
    'chevron-left': 'm14.5 6-6 6 6 6',
    'chevron-right': 'm9.5 6 6 6-6 6',
    'clipboard-check': 'M6 5h12v15H6zM9 5V3h6v2M9 12.5l2.2 2.2 4-4.2',
    close: 'm6 6 12 12M18 6 6 18',
    coins: 'M9 11c3 0 5-1.1 5-2.5S12 6 9 6 4 7.1 4 8.5 6 11 9 11Zm-5-2.5V14c0 1.4 2 2.5 5 2.5M14 8.5V11m1 7.5c3 0 5-1.1 5-2.5s-2-2.5-5-2.5-5 1.1-5 2.5 2 2.5 5 2.5Zm-5-2.5v2.5c0 1.4 2 2.5 5 2.5s5-1.1 5-2.5V16',
    copy: 'M9 9h11v11H9zM15 9V4H4v11h5',
    'corner-up-right': 'M5 19v-6a4 4 0 0 1 4-4h10m-4.5-4.5L19 9l-4.5 4.5',
    'credit-card': 'M3 6h18v13H3zM3 10.5h18M6.5 15H11',
    edit: 'M4 20h4L19 9l-4-4L4 16v4Zm8.5-12.5 4 4',
    external: 'M10 5H5v14h14v-5M14 4h6v6m0-6-9 9',
    file: 'M6 3h8l4 4v14H6zM14 3v4h4',
    'file-text': 'M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6',
    folder: 'M3 6h6l2 2.5h10V19H3z',
    general: 'M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16Zm0-6a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z',
    globe: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3Z',
    hash: 'M9.5 4 7.5 20M16.5 4l-2 16M4.5 9h16M3.5 15h16',
    history: 'M4 12a8 8 0 1 0 2.5-5.8L4 8.5M4 4v4.5h4.5M12 8v4.5l3 2',
    home: 'm3 11.5 9-8 9 8M5.5 9.5V20h13V9.5M10 20v-6h4v6',
    image: 'M3 5h18v14H3zM8.5 11a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3ZM3 16.5 8 13l3.5 3 4.5-4.5 5 4.5',
    key: 'M8 19a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm3-6.5L20 4m-4 4 3 3',
    layout: 'M3 4h18v16H3zM3 9h18M9.5 9v11',
    link: 'M10 14a4 4 0 0 0 5.7 0l3.1-3.1a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0l-3.1 3.1a4 4 0 0 0 5.7 5.7l1.1-1.1',
    list: 'M9 6h11M9 12h11M9 18h11M4.5 6v.1M4.5 12v.1M4.5 18v.1',
    logout: 'M14 4H5v16h9M10 12h10m-3.5-3.5L20 12l-3.5 3.5',
    mail: 'M3 5h18v14H3zM3.5 6l8.5 7 8.5-7',
    map: 'm3 6 6-2 6 2 6-2v14l-6 2-6-2-6 2zM9 4v14M15 6v14',
    'map-pin':
        'M12 21c4.3-4.3 6.5-7.7 6.5-10.5a6.5 6.5 0 0 0-13 0C5.5 13.3 7.7 16.7 12 21Zm0-8.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z',
    menu: 'M4 6.5h16M4 12h16M4 17.5h16',
    moon: 'M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5Z',
    package: 'M4 8.5 12 4l8 4.5v8L12 21l-8-4.5v-8Zm0 0 8 4.5 8-4.5M12 13v8M8 6.3l8 4.5V14',
    palette:
        'M12 3a9 9 0 1 0 0 18c1.5 0 2-1 1.5-2.2-.6-1.5.3-2.8 2-2.8H18c1.9 0 3-1.3 3-3.3C21 7.2 17 3 12 3ZM7.5 12v.1M10 7.5v.1M15 7.5v.1',
    percent: 'M19 5 5 19M7.5 10a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Zm9 9a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z',
    plus: 'M12 5v14M5 12h14',
    power: 'M12 3.5V12M7.2 6.5a8 8 0 1 0 9.6 0',
    printer: 'M7 9V4h10v5M7 17H4V9h16v8h-3M7 14h10v6H7z',
    puzzle: 'M4 8h4.5a2.3 2.3 0 1 1 4.5 0H17v4.5a2.3 2.3 0 1 1 0 4.5V20H4z',
    receipt: 'M5 3v18l2.3-1.5L9.7 21l2.3-1.5 2.3 1.5 2.4-1.5L19 21V3zM8.5 8h7M8.5 12h7',
    search: 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14Zm5-2 4.5 4.5',
    server: 'M4 4h16v7H4zM4 13h16v7H4zM7.5 7.5v.1M7.5 16.5v.1',
    settings:
        'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm0-12v3m0 12v3m9-9h-3M6 12H3m15.4-6.4-2.2 2.2M7.8 16.2l-2.2 2.2m0-12.8 2.2 2.2m8.4 8.4 2.2 2.2',
    shield: 'M12 3 5 5.5V11c0 4.5 2.8 8 7 10 4.2-2 7-5.5 7-10V5.5L12 3Z',
    'shield-check': 'M12 3 5 5.5V11c0 4.5 2.8 8 7 10 4.2-2 7-5.5 7-10V5.5L12 3Zm-3 9 2.2 2.2 4-4.2',
    'shopping-cart': 'M3 4h2.5l2.3 11h10.4L20.5 7.5H6.2M9 20v.1M17 20v.1',
    sliders: 'M4 7h9m4 0h3M4 17h3m4 0h9M15 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM9 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z',
    star: 'm12 4 2.5 5.2 5.5.8-4 4 1 5.7-5-2.7-5 2.7 1-5.7-4-4 5.5-.8L12 4Z',
    store: 'M4 10v10h16V10M3 9l2-5h14l2 5c0 1.5-1 2.5-2.3 2.5S16.5 10.5 16.5 9c0 1.5-1 2.5-2.25 2.5S12 10.5 12 9c0 1.5-1 2.5-2.25 2.5S7.5 10.5 7.5 9c0 1.5-1 2.5-2.2 2.5S3 10.5 3 9Zm7 11v-5h4v5',
    sun: 'M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm0-13v2m0 14v2m9-9h-2M5 12H3m15.4-6.4-1.4 1.4M7 17l-1.4 1.4m0-12.8L7 7m10 10 1.4 1.4',
    tag: 'M4 4h8l8.5 8.5-8 8L4 12V4Zm4.5 4.5v.1',
    trash: 'M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14M10 11v6M14 11v6',
    truck: 'M3 6h11v11H3zM14 10h4l3 3.5V17h-7M7 19.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm10 0a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z',
    unlink: 'M10 14a4 4 0 0 0 5.7 0M14 10a4 4 0 0 0-5.7 0l-3.1 3.1a4 4 0 0 0 5.7 5.7l1.1-1.1M12 6.3l1.1-1.1a4 4 0 0 1 5.7 5.7M4 4l16 16',
    user: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm-7.5 8.5c.8-3.8 3.7-5.5 7.5-5.5s6.7 1.7 7.5 5.5',
    users: 'M9 12a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7Zm-6.5 8c.6-3.3 3-5 6.5-5s5.9 1.7 6.5 5M15.5 5.3a3.5 3.5 0 0 1 0 6.4m2.5 3.9c2 .7 3.2 2.2 3.5 4.4',
} as const;

/** Name of a drawing this kit has. */
export type IconName = keyof typeof DRAWINGS;

/** The drawing called `name`, or the general one for a name the kit does not know. */
export function iconName(name: string | null | undefined): IconName {
    return name && Object.prototype.hasOwnProperty.call(DRAWINGS, name) ? (name as IconName) : 'general';
}

/** An icon beside a text; it says nothing to assistive technology, so an icon alone needs a label on its button or link. */
export function Icon({ name, className = 'size-5' }: { name: string | null | undefined; className?: string }) {
    const drawing = iconName(name);
    return (
        <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth={1.8}
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
            data-icon={drawing}
            className={`shrink-0 ${className}`}
        >
            <path d={DRAWINGS[drawing]} />
        </svg>
    );
}
