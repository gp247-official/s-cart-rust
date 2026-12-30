/**
 * Dashboard widget `core::AlertSummary`: one line about the system alerts, loaded after the page, naming at most two
 * critical ones.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-system-alerts
 * @aidlc-adr ADR-admin-shell-alerts-from-health-checks
 */

import { Deferred, Link, usePage } from '@inertiajs/react';
import { summaryTone, type AlertSummary as Summary } from '../lib/alerts';
import { useT } from '../lib/i18n';

const TONE = {
    critical: 'border-red-400 bg-red-50 text-red-900 dark:border-red-700 dark:bg-red-950 dark:text-red-100',
    review: 'border-amber-400 bg-amber-50 text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100',
    ok: 'border-green-400 bg-green-50 text-green-900 dark:border-green-800 dark:bg-green-950 dark:text-green-100',
};

/** The line; a waiting text until the server answered, and what to do when it could not. */
export default function AlertSummary() {
    const t = useT();
    return (
        <Deferred
            data="alertSummary"
            fallback={<Note text={t('admin.alerts.checking')} testId="admin-shell-alert-summary-waiting" />}
            rescue={<Note text={t('admin.alerts.summary_failed')} testId="admin-shell-alert-summary-failed" />}
        >
            <Line />
        </Deferred>
    );
}

/** A plain text in place of the line. */
function Note({ text, testId }: { text: string; testId: string }) {
    return (
        <p
            className="rounded-lg border border-gray-200 p-4 text-sm text-gray-500 dark:border-gray-700 dark:text-gray-400"
            data-testid={testId}
        >
            {text}
        </p>
    );
}

/** The line itself; nothing for somebody who may not see alerts. */
function Line() {
    const t = useT();
    const summary = usePage().props.alertSummary as Summary | null | undefined;
    if (!summary) {
        return null;
    }
    const tone = summaryTone(summary);
    const more = summary.critical - summary.named.length;
    const headline = {
        critical: t('admin.alerts.summary_critical_all', { count: String(summary.critical) }),
        review: t('admin.alerts.summary_review', { count: String(summary.warning + summary.info) }),
        ok: t('admin.alerts.summary_ok_all', { count: String(summary.ok) }),
    }[tone];
    return (
        <div
            className={`flex flex-wrap items-center justify-between gap-3 rounded-lg border p-4 text-sm ${TONE[tone]}`}
            data-testid="admin-shell-alert-summary"
            data-tone={tone}
        >
            <div>
                <p className="font-semibold">{headline}</p>
                {summary.named.length > 0 ? (
                    <p>
                        {summary.named.join(' · ')}
                        {more > 0 ? ` ${t('admin.alerts.and_more', { count: String(more) })}` : null}
                    </p>
                ) : null}
            </div>
            <Link
                href={summary.url}
                className="inline-block min-h-6 underline"
                data-testid="admin-shell-alert-summary-link"
            >
                {t(tone === 'ok' ? 'admin.alerts.details' : 'admin.alerts.view_all')}
            </Link>
        </div>
    );
}
