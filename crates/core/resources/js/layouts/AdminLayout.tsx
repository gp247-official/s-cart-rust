/**
 * The admin shell around every signed-in screen: sidebar built from the `menu` shared prop, in groups that open and close;
 * top bar with the header widgets, language, dark mode and the administrator; the title of the screen with its actions;
 * and the flashed status. On a small screen the sidebar lies over the page until it is closed.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-inertia-react-shell
 * @aidlc-story US-admin-shell-grouped-navigation
 * @aidlc-story US-AUI-001
 * @aidlc-story US-AUI-003
 * @aidlc-story US-admin-shell-plugin-ui-slots
 * @aidlc-adr ADR-admin-shell-grouped-navigation
 */

import { Head, Link, usePage } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { Icon } from '../components/Icon';
import { LocaleSwitcher } from '../components/LocaleSwitcher';
import WidgetSlot from '../components/WidgetSlot';
import { StatusMessage } from '../components/form';
import { I18nProvider, useT } from '../lib/i18n';
import { activeLink, holds, menuUrl, OPEN_GROUPS_KEY, readOpenGroups, withGroup } from '../lib/menu';
import { adminUrl, statusMessage, type AdminSharedProps, type MenuNode } from '../lib/types';

type AdminLayoutProps = {
    titleKey: string;
    /** Heading of the screen when it says more than its title, such as the number of an order. */
    heading?: ReactNode;
    /** Line under the heading. */
    summary?: ReactNode;
    /** Buttons beside the heading. */
    actions?: ReactNode;
    /** Way back to the list the screen belongs to. */
    back?: { href: string; label: string; testId: string };
    children: ReactNode;
};

const DARK_MODE_KEY = 'gp247-admin-dark';

/** Square button or link of the top bar holding only an icon. */
const ICON_BUTTON =
    'inline-flex size-11 shrink-0 items-center justify-center rounded-md hover:bg-gray-100 dark:hover:bg-gray-700';

/** Frame of an admin page, shown once the admin dictionary is loaded. */
export default function AdminLayout(props: AdminLayoutProps) {
    const { i18n } = usePage<AdminSharedProps>().props;
    return (
        <I18nProvider url={i18n.url}>
            <AdminFrame {...props} />
        </I18nProvider>
    );
}

/** Dark mode stored in the browser (a display preference, not a setting of the site). */
function useDarkMode(): [boolean, () => void] {
    const [dark, setDark] = useState(
        () => typeof window !== 'undefined' && localStorage.getItem(DARK_MODE_KEY) === '1',
    );
    useEffect(() => {
        document.documentElement.classList.toggle('dark', dark);
        localStorage.setItem(DARK_MODE_KEY, dark ? '1' : '0');
    }, [dark]);
    return [dark, () => setDark((value) => !value)];
}

/** Whether the sidebar lies over the page on a small screen; Escape closes it and gives the focus back to its button. */
function useMenuOverlay(button: RefObject<HTMLButtonElement | null>, sidebar: RefObject<HTMLElement | null>) {
    const [open, setOpen] = useState(false);
    const close = useCallback(() => {
        setOpen(false);
        button.current?.focus();
    }, [button]);
    useEffect(() => {
        if (!open) {
            return;
        }
        sidebar.current?.focus();
        const escape = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                close();
            }
        };
        document.addEventListener('keydown', escape);
        return () => document.removeEventListener('keydown', escape);
    }, [open, close, sidebar]);
    return { open, show: () => setOpen(true), close };
}

function AdminFrame({ titleKey, heading, summary, actions, back, children }: AdminLayoutProps) {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const { app, menu } = page.props;
    const button = useRef<HTMLButtonElement>(null);
    const sidebar = useRef<HTMLElement>(null);
    const overlay = useMenuOverlay(button, sidebar);
    const title = t(titleKey);
    return (
        <div className="min-h-screen bg-gray-100 text-gray-900 dark:bg-gray-950 dark:text-gray-100">
            <Head title={title} />
            <a
                href="#admin-content"
                className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-40 focus:rounded-md focus:bg-white focus:px-4 focus:py-3 focus:text-gray-900"
            >
                {t('admin.skip_to_content')}
            </a>
            {overlay.open ? (
                <button
                    type="button"
                    tabIndex={-1}
                    aria-label={t('admin.close_menu')}
                    className="fixed inset-0 z-20 bg-black/50 lg:hidden"
                    onClick={overlay.close}
                    data-testid="admin-shell-layout-menu-backdrop"
                />
            ) : null}
            <aside
                ref={sidebar}
                tabIndex={-1}
                className={`fixed inset-y-0 left-0 z-30 flex w-72 max-w-[85vw] flex-col overflow-y-auto overscroll-contain border-r border-gray-200 bg-white pb-6 outline-none lg:visible lg:w-62 dark:border-gray-700 dark:bg-gray-800 ${
                    overlay.open ? 'visible' : 'invisible'
                }`}
                data-testid="admin-shell-layout-sidebar"
            >
                <div className="sticky top-0 z-10 flex min-h-16 items-center justify-between gap-2 bg-white px-3 dark:bg-gray-800">
                    <Link
                        href={menuUrl('', app.adminPrefix)}
                        className="min-w-0 rounded-md px-2 py-2 text-lg font-bold wrap-anywhere"
                        data-testid="admin-shell-layout-home-link"
                    >
                        {app.name}
                    </Link>
                    <button
                        type="button"
                        className={`${ICON_BUTTON} lg:hidden`}
                        aria-label={t('admin.close_menu')}
                        onClick={overlay.close}
                        data-testid="admin-shell-layout-menu-close"
                    >
                        <Icon name="close" />
                    </button>
                </div>
                <Menu menu={menu} url={page.url} adminPrefix={app.adminPrefix} />
            </aside>
            <div className="lg:pl-62">
                <header className="sticky top-0 z-10 flex min-h-16 items-center gap-1 border-b border-gray-200 bg-white px-2 sm:px-6 dark:border-gray-700 dark:bg-gray-800">
                    <button
                        ref={button}
                        type="button"
                        className={`${ICON_BUTTON} lg:hidden`}
                        onClick={overlay.show}
                        aria-expanded={overlay.open}
                        aria-label={t('admin.toggle_menu')}
                        data-testid="admin-shell-layout-menu-toggle"
                    >
                        <Icon name="menu" className="size-6" />
                    </button>
                    <TopBar />
                </header>
                <main
                    id="admin-content"
                    tabIndex={-1}
                    className="mx-auto max-w-7xl space-y-4 px-4 pt-4 pb-12 outline-none sm:px-6"
                >
                    <div className="space-y-1">
                        {back ? (
                            <Link
                                href={back.href}
                                className="inline-flex min-h-9 items-center gap-1 text-sm text-gray-600 hover:underline dark:text-gray-300"
                                data-testid={back.testId}
                            >
                                <Icon name="chevron-left" className="size-4" />
                                {back.label}
                            </Link>
                        ) : null}
                        <div className="flex flex-wrap items-start justify-between gap-3">
                            <div className="min-w-0 space-y-1.5">
                                <h1 className="text-2xl font-semibold wrap-anywhere">{heading ?? title}</h1>
                                {summary}
                            </div>
                            {actions ? <div className="flex flex-wrap gap-2">{actions}</div> : null}
                        </div>
                    </div>
                    {/* WHY sticky: a save far down the page answers here, where the administrator would not see it. */}
                    <div className="sticky top-18 z-10 empty:hidden">
                        <StatusMessage message={statusMessage(page)} testId="admin-shell-layout-status" />
                    </div>
                    {children}
                </main>
            </div>
        </div>
    );
}

/** Header widgets, language, dark mode and the administrator. */
function TopBar() {
    const t = useT();
    const { app, auth, headerWidgets } = usePage<AdminSharedProps>().props;
    const [dark, toggleDark] = useDarkMode();
    return (
        <div className="flex flex-1 items-center justify-end gap-1 text-sm">
            {headerWidgets.map((widget) => (
                <div key={widget.key} data-testid="admin-shell-layout-header-widget" data-widget={widget.key}>
                    <WidgetSlot component={widget.component} />
                </div>
            ))}
            <LocaleSwitcher testId="admin-shell-layout-locale" />
            <button
                type="button"
                className={ICON_BUTTON}
                onClick={toggleDark}
                aria-pressed={dark}
                aria-label={t('admin.dark_mode')}
                title={t('admin.dark_mode')}
                data-testid="admin-shell-layout-dark-mode"
            >
                <Icon name={dark ? 'sun' : 'moon'} />
            </button>
            <span
                className="max-w-40 truncate px-2 font-semibold max-sm:sr-only"
                title={auth.user?.name}
                data-testid="admin-shell-layout-user"
            >
                {auth.user?.name}
            </span>
            <Link
                href={adminUrl('/auth/logout', app.adminPrefix)}
                method="post"
                as="button"
                className={ICON_BUTTON}
                aria-label={t('admin.logout')}
                title={t('admin.logout')}
                data-testid="admin-shell-layout-logout"
            >
                <Icon name="logout" />
            </Link>
        </div>
    );
}

/** The sidebar entries; the group of the current page stands open, the others as the administrator left them. */
function Menu({ menu, url, adminPrefix }: { menu: MenuNode[]; url: string; adminPrefix: string }) {
    const t = useT();
    const active = activeLink(menu, url, adminPrefix)?.key;
    const nav = useRef<HTMLElement>(null);
    const [open, setOpen] = useState(() => readOpenGroups(localStorage.getItem(OPEN_GROUPS_KEY)));
    // WHY: every screen draws the sidebar anew, which would start at its top; the entry of the page is brought into view.
    useEffect(() => {
        const entry = nav.current?.querySelector('[aria-current]');
        const sidebar = nav.current?.parentElement;
        if (entry && sidebar && entry.getBoundingClientRect().bottom > sidebar.getBoundingClientRect().bottom) {
            // WHY not scrollIntoView: it also moves where the Tab key starts, past the link that skips the menu.
            sidebar.scrollTop += entry.getBoundingClientRect().bottom - sidebar.getBoundingClientRect().bottom + 24;
        }
    }, [active]);
    const toggle = (key: string, isOpen: boolean) => {
        const next = withGroup(open, key, isOpen);
        setOpen(next);
        localStorage.setItem(OPEN_GROUPS_KEY, JSON.stringify(next));
    };
    return (
        <nav ref={nav} aria-label={t('admin.toggle_menu')} className="space-y-0.5 px-3 text-sm">
            {menu.map((node) =>
                node.path === null ? (
                    <MenuGroup
                        key={node.key}
                        node={node}
                        adminPrefix={adminPrefix}
                        active={active}
                        url={url}
                        remembered={open.includes(node.key)}
                        onToggle={toggle}
                    />
                ) : (
                    <MenuLink key={node.key} node={node} adminPrefix={adminPrefix} active={active} url={url} top />
                ),
            )}
        </nav>
    );
}

type MenuGroupProps = {
    node: MenuNode;
    adminPrefix: string;
    active: string | undefined;
    url: string;
    remembered: boolean;
    onToggle: (key: string, open: boolean) => void;
};

/** A group with its links; a group inside a group reads as a heading. */
function MenuGroup({ node, adminPrefix, active, url, remembered, onToggle }: MenuGroupProps) {
    const t = useT();
    const current = holds(node, active);
    // WHY apart from what is remembered: opening a page must not leave its group open for good.
    const [open, setOpen] = useState(remembered || current);
    return (
        <details
            open={open}
            className="group"
            onToggle={(event) => setOpen(event.currentTarget.open)}
            data-testid={`admin-shell-menu-${node.key}`}
        >
            <summary
                className="flex min-h-11 list-none items-center gap-3 rounded-md px-2.5 font-semibold hover:bg-gray-100 dark:hover:bg-gray-700 [&::-webkit-details-marker]:hidden"
                onClick={() => onToggle(node.key, !open)}
            >
                <Icon name={node.icon} className={`size-5 ${current ? 'text-brand-600 dark:text-brand-300' : ''}`} />
                <span className="min-w-0 flex-1 wrap-anywhere">{t(node.label)}</span>
                <Icon name="chevron-down" className="size-4 transition-transform group-open:rotate-180" />
            </summary>
            <div className="pb-1">
                {node.children.map((child) =>
                    child.path === null ? (
                        <div key={child.key} data-testid={`admin-shell-menu-${child.key}`}>
                            <p className="px-2.5 pt-2 pl-10.5 text-xs font-semibold text-gray-500 dark:text-gray-400">
                                {t(child.label)}
                            </p>
                            {child.children.map((link) => (
                                <MenuLink
                                    key={link.key}
                                    node={link}
                                    adminPrefix={adminPrefix}
                                    active={active}
                                    url={url}
                                />
                            ))}
                        </div>
                    ) : (
                        <MenuLink key={child.key} node={child} adminPrefix={adminPrefix} active={active} url={url} />
                    ),
                )}
            </div>
        </details>
    );
}

type MenuLinkProps = {
    node: MenuNode;
    adminPrefix: string;
    active: string | undefined;
    url: string;
    /** An entry of its own, beside the groups. */
    top?: boolean;
};

/** One link of the sidebar. */
function MenuLink({ node, adminPrefix, active, url, top = false }: MenuLinkProps) {
    const t = useT();
    const href = menuUrl(node.path ?? '', adminPrefix);
    const current = node.key === active;
    const itself = current && url.split(/[?#]/)[0] === href;
    return (
        <Link
            href={href}
            className={`flex items-center gap-3 rounded-md px-2.5 wrap-anywhere ${top ? 'min-h-11 font-semibold' : 'min-h-9 py-1.5 pl-10.5'} ${
                current
                    ? 'bg-brand-50 font-semibold text-brand-700 dark:bg-brand-950 dark:text-brand-200'
                    : 'hover:bg-gray-100 dark:hover:bg-gray-700'
            }`}
            aria-current={itself ? 'page' : current ? 'true' : undefined}
            data-testid={`admin-shell-menu-${node.key}`}
        >
            {top ? <Icon name={node.icon} /> : null}
            {t(node.label)}
        </Link>
    );
}
