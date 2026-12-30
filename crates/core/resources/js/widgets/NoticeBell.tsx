/**
 * Header widget `core::NoticeBell`: the number of unread notices and the newest ones, kept up to date without loading the
 * page again. A notice leads to its record.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-realtime-notifications
 * @aidlc-adr ADR-admin-shell-realtime-notifications
 */

import { Link, router, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Icon } from '../components/Icon';
import { countBadge } from '../lib/alerts';
import { useT } from '../lib/i18n';
import { localTime, markAllRead, noticeFeed, refreshNotices, type NoticeItem } from '../lib/notices';
import { adminUrl, type AdminSharedProps } from '../lib/types';

const testId = (element: string) => `admin-shell-notice-${element}`;

/** The bell and its panel. */
export default function NoticeBell() {
    const { app, auth } = usePage<AdminSharedProps>().props;
    return auth.user ? <Bell base={adminUrl('/notice', app.adminPrefix)} admin={auth.user.id} /> : null;
}

/** The bell of administrator `admin`; `base` is the address of the notices screen. */
function Bell({ base, admin }: { base: string; admin: string }) {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const feed = noticeFeed(base, admin);
    const { unread, items, loaded, failed } = useSyncExternalStore(feed.subscribe, feed.snapshot);
    const [open, setOpen] = useState(false);
    const [marking, setMarking] = useState(false);
    const root = useRef<HTMLDivElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const badge = countBadge(unread);
    const name = badge ? `${t('admin.notice.bell')}: ${t('admin.notice.unread_count', { count: badge })}` : null;

    const { locale } = page.props;
    useEffect(() => feed.speak(locale), [feed, locale]);
    useEffect(() => {
        if (!open) {
            return;
        }
        const outside = (event: Event) => {
            if (event.target instanceof Node && !root.current?.contains(event.target)) {
                setOpen(false);
            }
        };
        const escape = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                setOpen(false);
                button.current?.focus();
            }
        };
        document.addEventListener('pointerdown', outside);
        document.addEventListener('focusin', outside);
        document.addEventListener('keydown', escape);
        return () => {
            document.removeEventListener('pointerdown', outside);
            document.removeEventListener('focusin', outside);
            document.removeEventListener('keydown', escape);
        };
    }, [open]);

    const markAll = async () => {
        setMarking(true);
        try {
            await markAllRead(base);
        } catch {
            // The number stays, which says it.
        }
        await feed.refresh();
        setMarking(false);
        // WHY: the button that had the focus is gone when nothing is unread.
        button.current?.focus();
        if (page.component === 'core::notice/Index') {
            router.reload();
        }
    };
    const follow = (item: NoticeItem) => {
        setOpen(false);
        router.post(`${base}/${item.id}/open`, {}, { onFinish: refreshNotices });
    };

    return (
        <div ref={root} className="relative">
            <button
                ref={button}
                type="button"
                onClick={() => setOpen((value) => !value)}
                aria-expanded={open}
                aria-label={name ?? t('admin.notice.bell')}
                title={name ?? t('admin.notice.bell')}
                className="relative inline-flex size-11 items-center justify-center rounded-md hover:bg-gray-100 dark:hover:bg-gray-700"
                data-testid={testId('bell')}
            >
                <Icon name="bell" />
                {badge ? (
                    <span
                        className="absolute top-0.5 right-0 min-w-4.5 rounded-full bg-red-600 px-1 text-center text-xs font-semibold text-white"
                        data-testid={testId('badge')}
                    >
                        {badge}
                    </span>
                ) : null}
            </button>
            <span role="status" className="sr-only">
                {name}
            </span>
            {open ? (
                <section
                    aria-label={t('admin.notice.bell')}
                    className="fixed top-17 right-2 z-30 w-96 max-w-[calc(100vw-1rem)] rounded-lg bg-white shadow-xl ring-1 ring-gray-200 lg:absolute lg:top-full lg:right-0 lg:mt-2 dark:bg-gray-800 dark:ring-gray-700"
                    data-testid={testId('panel')}
                >
                    <header className="flex items-center justify-between gap-4 border-b border-gray-200 px-4 py-2 dark:border-gray-700">
                        <h2 className="font-semibold">{t('admin.notice.bell')}</h2>
                        {unread > 0 ? (
                            <button
                                type="button"
                                disabled={marking}
                                onClick={() => void markAll()}
                                className="text-brand-600 hover:underline disabled:opacity-60 dark:text-brand-400"
                                data-testid={testId('mark-all')}
                            >
                                {t('admin.notice.mark_all_read')}
                            </button>
                        ) : null}
                    </header>
                    {failed ? (
                        <p role="alert" className="px-4 py-2 text-sm text-amber-700 dark:text-amber-300">
                            {t('admin.notice.load_failed')}
                        </p>
                    ) : null}
                    <ul className="max-h-96 divide-y divide-gray-100 overflow-y-auto dark:divide-gray-700">
                        {items.map((item) => (
                            <li key={item.id}>
                                <button
                                    type="button"
                                    onClick={() => follow(item)}
                                    className="block w-full px-4 py-2 text-left hover:bg-gray-50 dark:hover:bg-gray-700"
                                    data-testid={testId('item')}
                                    data-read={item.read}
                                >
                                    <span className={`block break-words ${item.read ? '' : 'font-semibold'}`}>
                                        {item.text}
                                        {item.read ? null : (
                                            <span className="sr-only"> ({t('admin.notice.filter_unread')})</span>
                                        )}
                                    </span>
                                    <span className="block text-xs text-gray-500 dark:text-gray-400">
                                        {item.kind} · {localTime(item.createdAt, locale)}
                                    </span>
                                </button>
                            </li>
                        ))}
                    </ul>
                    {loaded && items.length === 0 ? (
                        <p
                            className="px-4 py-6 text-center text-gray-500 dark:text-gray-400"
                            data-testid={testId('empty')}
                        >
                            {t('admin.notice.empty')}
                        </p>
                    ) : null}
                    <footer className="border-t border-gray-200 px-4 py-2 text-center dark:border-gray-700">
                        <Link
                            href={base}
                            onClick={() => setOpen(false)}
                            className="text-brand-600 hover:underline dark:text-brand-400"
                            data-testid={testId('view-all')}
                        >
                            {t('admin.notice.view_all')}
                        </Link>
                    </footer>
                </section>
            ) : null}
        </div>
    );
}
