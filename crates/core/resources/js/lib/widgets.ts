/**
 * Resolves widget names from the slot registry to React modules (ADR-admin-shell-ui-slot-registry).
 *
 * A crate ships a widget as `crates/<crate>/resources/js/widgets/<Component>.tsx` and registers it as
 * `<crate>::<Component>`. The application globs the widget files once (Vite needs literal patterns) and hands
 * them to `configureWidgets`.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-plugin-ui-slots
 * @aidlc-story US-UI-009
 * @aidlc-adr ADR-admin-shell-ui-slot-registry
 */

import { CRATE_SEPARATOR, type PageLoader } from './pages';

const CRATE_WIDGET = /^(?:\.\.\/)+crates\/([^/]+)\/resources\/js\/widgets\/(.+)\.(tsx|jsx|ts|js)$/;

/** Columns of the dashboard grid (`DASHBOARD_COLUMNS` on the server). */
export const DASHBOARD_COLUMNS = 12;

// WHY: Tailwind only ships classes it finds written out in full, so every span is spelled here.
const SPANS: readonly string[] = [
    'sm:col-span-6 lg:col-span-1',
    'sm:col-span-6 lg:col-span-2',
    'sm:col-span-6 lg:col-span-3',
    'sm:col-span-4',
    'lg:col-span-5',
    'lg:col-span-6',
    'lg:col-span-7',
    'lg:col-span-8',
    'lg:col-span-9',
    'lg:col-span-10',
    'lg:col-span-11',
    'lg:col-span-12',
];

/** The widget name of a file found by `import.meta.glob`, or `null` outside a crate's `widgets` directory. */
export function widgetName(path: string): string | null {
    const match = CRATE_WIDGET.exec(path);
    return match ? `${match[1]}${CRATE_SEPARATOR}${match[2]}` : null;
}

/** Every widget module, by widget name. */
export function buildWidgetRegistry(files: Record<string, PageLoader>): Map<string, PageLoader> {
    const registry = new Map<string, PageLoader>();
    for (const [path, loader] of Object.entries(files)) {
        const name = widgetName(path);
        if (name !== null) {
            registry.set(name, loader);
        }
    }
    return registry;
}

/** Grid classes of a dashboard widget `width` columns wide (a narrow one shares its row from 640px on, the others from 1024px on). */
export function widgetSpan(width: number): string {
    const columns = Math.min(Math.max(Math.trunc(width) || DASHBOARD_COLUMNS, 1), DASHBOARD_COLUMNS);
    return `col-span-12 ${SPANS[columns - 1]}`;
}

let widgets: Map<string, PageLoader> = new Map();

/** Hands the application's widget modules to the shell; called once from the application entry. */
export function configureWidgets(registry: Map<string, PageLoader>): void {
    widgets = registry;
}

/** The loader of a widget, or `undefined` when no installed crate ships it (the slot then stays empty). */
export function widgetLoader(name: string): PageLoader | undefined {
    return widgets.get(name);
}
