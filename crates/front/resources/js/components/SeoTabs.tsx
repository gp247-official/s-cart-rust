/**
 * The two tabs of a form with SEO settings, as in S-Cart: the content itself, and how search engines show it. Both stay
 * in the form, so one save posts both; a tab with a refused field is marked, and opens when nothing on the other is refused.
 *
 * AI-DLC: unit seo · story US-SEO-001
 * @aidlc-unit seo
 * @aidlc-story US-SEO-001
 */

import { useEffect, useState, type ReactNode } from 'react';
import { useT } from '@gp247-core/lib/i18n';
import { tabAfter, tabsRefused, type SeoTab } from './seoTabRules';

type SeoTabsProps = {
    /** Errors of the whole form; a new object after every refused save. */
    errors: Partial<Record<string, string>>;
    /** The SEO panel. */
    seo: ReactNode;
    /** Layout of the first tab. */
    className?: string;
    /** Start of the ids and `data-testid`s: `<testId>-tab-seo`, `<testId>-panel-seo`. */
    testId: string;
    /** Everything else of the form. */
    children: ReactNode;
};

/** The tabs with their panels. */
export function SeoTabs({ errors, seo, className = 'space-y-4', testId, children }: SeoTabsProps) {
    const t = useT();
    const [tab, setTab] = useState<SeoTab>('general');
    // WHY: a refused field on the tab that is not open would look like a save that did nothing.
    useEffect(() => setTab((current) => tabAfter(current, errors)), [errors]);
    const refused = tabsRefused(errors);
    const panel = (key: SeoTab, content: ReactNode, look?: string) => (
        <div
            id={`${testId}-panel-${key}`}
            role="tabpanel"
            aria-labelledby={`${testId}-tab-${key}`}
            // WHY a class and not `hidden`: a layout such as `grid` would show the panel in spite of the attribute.
            className={tab === key ? look : 'hidden'}
            data-testid={`${testId}-panel-${key}`}
        >
            {content}
        </div>
    );
    return (
        <>
            <div
                className="flex gap-2 border-b border-gray-200 dark:border-gray-700"
                role="tablist"
                aria-label={t('admin.tabs')}
            >
                {(['general', 'seo'] as const).map((key) => (
                    <button
                        key={key}
                        id={`${testId}-tab-${key}`}
                        type="button"
                        role="tab"
                        aria-selected={tab === key}
                        aria-controls={`${testId}-panel-${key}`}
                        onClick={() => setTab(key)}
                        className={`min-h-11 border-b-2 px-4 py-2 text-sm font-semibold ${
                            tab === key
                                ? 'border-brand-600 text-brand-700 dark:border-brand-300 dark:text-brand-300'
                                : 'border-transparent text-gray-600 hover:text-gray-900 dark:text-gray-300 dark:hover:text-white'
                        }`}
                        data-testid={`${testId}-tab-${key}`}
                    >
                        {t(key === 'seo' ? 'admin.seo.panel_title' : 'admin.product.tab_general')}
                        {refused.includes(key) ? (
                            <span className="ml-1.5 text-red-600 dark:text-red-400">
                                <span aria-hidden="true">●</span>
                                <span className="sr-only">{t('admin.tab_refused')}</span>
                            </span>
                        ) : null}
                    </button>
                ))}
            </div>
            {panel('seo', seo)}
            {panel('general', children, className)}
        </>
    );
}
