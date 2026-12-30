/**
 * Shared props every admin page receives (ADR-admin-shell-shared-props-contract).
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-inertia-react-shell
 * @aidlc-adr ADR-admin-shell-shared-props-contract
 */

import type { AdminCan } from './can';

/** What an admin page may show about the signed-in administrator. */
export type AdminSummary = {
    id: string;
    name: string;
    username: string;
    avatar: string | null;
};

/** One sidebar entry: a link (`path` relative to the admin prefix) or a group of links (`path` is `null`). */
export type MenuNode = {
    key: string;
    /** Translation key of the label. */
    label: string;
    icon: string | null;
    path: string | null;
    children: MenuNode[];
};

/** A header widget the administrator may see: a crate component, `<crate>::<Component>`. */
export type HeaderWidget = { key: string; component: string };

/** A dashboard widget the administrator may see, `width` columns out of 12. */
export type DashboardWidget = { key: string; component: string; width: number };

/** Store the page works on; the picker shows only when `scopeActive`. */
export type StoreSummary = { id: string; isRoot: boolean; scopeActive: boolean };

/** Whether the store picker shows: only for a root administrator when several stores run. */
export function storePickerVisible(store: StoreSummary): boolean {
    return store.scopeActive && store.isRoot;
}

/** An admin language offered in the switcher. */
export type AdminLanguage = { code: string; name: string; rtl: boolean };

/** Props shared by the admin shell with every admin page. */
export type AdminSharedProps = {
    auth: { user: AdminSummary | null; can?: AdminCan | null };
    menu: MenuNode[];
    headerWidgets: HeaderWidget[];
    /** Critical system alerts as last counted (`null`: not counted lately); `null` for anyone but an administrator. */
    criticalAlerts?: { count: number | null } | null;
    store: StoreSummary;
    locale: string;
    /** Active admin languages, in display order. */
    locales: AdminLanguage[];
    /** Dictionary of the admin locale; `null` when the application replaced the core routes. */
    i18n: { version: number; url: string | null };
    /** Notice shown after a form was posted with an expired session token (CSRF), in the admin language. */
    pageExpired?: string | null;
    /** `version` is shared with signed-in administrators only. */
    app: { name: string; version: string | null; adminPrefix: string };
};

/** Flash key of the one-shot status message set by the server (`inertia::flash("status", …)`). */
export const STATUS_FLASH = 'status';

/** The flashed status message, when the server set a text one. */
export function flashedStatus(flash: Readonly<Record<string, unknown>> | undefined): string | undefined {
    const value = flash?.[STATUS_FLASH];
    return typeof value === 'string' ? value : undefined;
}

/** The status message to show: the flashed one, else the notice of a form whose session token expired. */
export function statusMessage(page: {
    flash?: Readonly<Record<string, unknown>>;
    props: Pick<Partial<AdminSharedProps>, 'pageExpired'>;
}): string | undefined {
    return flashedStatus(page.flash) ?? page.props.pageExpired ?? undefined;
}

/** Validation errors keyed by field, as Inertia hands them to a page. */
export type FieldErrors = Partial<Record<string, string>>;

/** An admin URL below the configured prefix: `adminUrl("/auth/login", "/gp247_admin")`. */
export function adminUrl(path: string, prefix: string): string {
    return `${prefix}${path}`;
}
