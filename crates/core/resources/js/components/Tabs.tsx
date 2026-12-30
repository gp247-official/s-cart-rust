/**
 * Tab bar of the admin kit (ADR-admin-shell-react-component-kit): each tab is a link to its own screen, so a
 * tab can be bookmarked and opened in a new window.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-config-hub-tab-registry
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-config-hub-tab-registry
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { Link } from '@inertiajs/react';
import { useT } from '../lib/i18n';

/** A tab linking to `url`. */
export type TabLink = { key: string; label: string; url: string };

/** The tabs, `active` highlighted. */
export function Tabs({ tabs, active, testId }: { tabs: TabLink[]; active: string; testId: string }) {
    const t = useT();
    return (
        <nav
            className="mb-6 flex gap-1 overflow-x-auto border-b border-gray-200 dark:border-gray-700"
            aria-label={t('admin.tabs')}
        >
            {tabs.map((tab) => {
                const current = tab.key === active;
                return (
                    <Link
                        key={tab.key}
                        href={tab.url}
                        aria-current={current ? 'page' : undefined}
                        data-testid={`${testId}-${tab.key}`}
                        className={`border-b-2 px-4 py-2 text-sm font-medium whitespace-nowrap ${
                            current
                                ? 'border-brand-600 text-brand-600 dark:text-brand-400'
                                : 'border-transparent text-gray-600 hover:border-gray-300 hover:text-gray-900 dark:text-gray-300'
                        }`}
                    >
                        {tab.label}
                    </Link>
                );
            })}
        </nav>
    );
}
