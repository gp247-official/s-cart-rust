/**
 * Small list helpers of the SEO screens: the URL of a list state (only what differs from the default is written)
 * and a previous / next pager over a known total.
 *
 * AI-DLC: unit seo · story US-SEO-006
 * @aidlc-unit seo
 * @aidlc-story US-SEO-006
 * @aidlc-story US-SEO-not-found-log
 */

import { Button } from '@gp247-core/components/Button';
import { useT } from '@gp247-core/lib/i18n';

/** `base` with the non-empty entries of `state` as its query string. */
export function listUrl(base: string, state: Record<string, string | number | null | undefined>): string {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(state)) {
        if (value !== null && value !== undefined && value !== '' && !(key === 'page' && Number(value) <= 1)) {
            query.set(key, String(value));
        }
    }
    const text = query.toString();
    return text ? `${base}?${text}` : base;
}

/** Number of pages of `total` rows. */
export function pageCount(total: number, perPage: number): number {
    return Math.max(1, Math.ceil(total / Math.max(1, perPage)));
}

type PagerProps = { page: number; perPage: number; total: number; onPage: (page: number) => void; testId: string };

/** Previous / next pager; nothing when everything fits on one page. */
export function Pager({ page, perPage, total, onPage, testId }: PagerProps) {
    const t = useT();
    const last = pageCount(total, perPage);
    if (last <= 1) {
        return null;
    }
    return (
        <nav
            aria-label={t('admin.pagination')}
            className="mt-4 flex items-center justify-between text-sm"
            data-testid={testId}
        >
            <span className="text-gray-600 dark:text-gray-300" data-testid={`${testId}-range`}>
                {page} / {last} · {total}
            </span>
            <div className="flex gap-2">
                <Button
                    variant="secondary"
                    disabled={page <= 1}
                    onClick={() => onPage(page - 1)}
                    testId={`${testId}-previous`}
                    aria-label={t('admin.previous_page')}
                >
                    ‹
                </Button>
                <Button
                    variant="secondary"
                    disabled={page >= last}
                    onClick={() => onPage(page + 1)}
                    testId={`${testId}-next`}
                    aria-label={t('admin.next_page')}
                >
                    ›
                </Button>
            </div>
        </nav>
    );
}
