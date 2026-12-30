/**
 * "System alerts" (`core::system/SystemAlerts`), for administrators only: what the health checks of every crate found,
 * by urgency, filtered in the browser, with the screen where each problem is fixed and a button checking again.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-system-alerts-page
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-system-alerts-page
 * @aidlc-adr ADR-admin-shell-alerts-from-health-checks
 */

import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import AdminLayout from '../../layouts/AdminLayout';
import { FILTERS, grouped, shows, type Alert, type AlertFilter, type AlertLevel } from '../../lib/alerts';
import { useT } from '../../lib/i18n';

type SystemAlertsProps = { alerts: Alert[]; checkedAt: number | null };

const testId = (element: string) => `admin-shell-system-alerts-${element}`;

const BAR: Record<AlertLevel, string> = {
    critical: 'border-red-500',
    warning: 'border-amber-500',
    info: 'border-blue-500',
    unchecked: 'border-gray-400',
    ok: 'border-green-500',
};

/** The page. */
export default function SystemAlertsPage({ alerts, checkedAt }: SystemAlertsProps) {
    const t = useT();
    const [filter, setFilter] = useState<AlertFilter>('all');
    const [checking, setChecking] = useState(false);
    const recheck = () =>
        router.post(
            `${window.location.pathname}/recheck`,
            {},
            { preserveScroll: true, onStart: () => setChecking(true), onFinish: () => setChecking(false) },
        );
    const groups = grouped(alerts, filter);
    const title: Record<AlertLevel, string> = {
        critical: t('admin.alerts.filter_critical'),
        warning: t('admin.alerts.filter_warning'),
        info: t('admin.alerts.group_info'),
        unchecked: t('admin.alerts.group_unchecked'),
        ok: t('admin.alerts.filter_ok'),
    };
    return (
        <AdminLayout titleKey="admin.alerts.title">
            <Card
                hint={t('admin.alerts.subtitle')}
                title={t('admin.alerts.title')}
                testId={testId('page')}
                actions={
                    <div className="flex items-center gap-3 text-sm">
                        {checkedAt ? (
                            <span className="text-gray-500 dark:text-gray-400" data-testid={testId('checked-at')}>
                                {t('admin.alerts.checked_at', { time: new Date(checkedAt * 1000).toLocaleString() })}
                            </span>
                        ) : null}
                        <Button variant="secondary" busy={checking} onClick={recheck} testId={testId('recheck')}>
                            {t('admin.alerts.recheck')}
                        </Button>
                    </div>
                }
            >
                <div className="mb-4 flex flex-wrap gap-2" role="group" aria-label={t('action.filter')}>
                    {FILTERS.map((name) => (
                        <button
                            key={name}
                            type="button"
                            aria-pressed={filter === name}
                            onClick={() => setFilter(name)}
                            className={`rounded-full border px-3 py-1 text-sm ${
                                filter === name
                                    ? 'border-brand-600 bg-brand-600 text-white'
                                    : 'border-field dark:border-gray-500'
                            }`}
                            data-testid={testId(`filter-${name}`)}
                        >
                            {t(`admin.alerts.filter_${name}`)} (
                            {alerts.filter(({ level }) => shows(name, level)).length})
                        </button>
                    ))}
                </div>
                {groups.length === 0 ? (
                    <EmptyState message={t('admin.alerts.empty_filter')} testId={testId('empty')} />
                ) : (
                    <div className="space-y-6">
                        {groups.map((group) => (
                            <section key={group.level} data-testid={testId(`group-${group.level}`)}>
                                <h3 className="mb-2 text-sm font-semibold">
                                    {title[group.level]} ({group.alerts.length})
                                </h3>
                                <ul className="space-y-2">
                                    {group.alerts.map((alert) => (
                                        <AlertRow key={alert.key} alert={alert} />
                                    ))}
                                </ul>
                            </section>
                        ))}
                    </div>
                )}
            </Card>
        </AdminLayout>
    );
}

/** One alert. */
function AlertRow({ alert }: { alert: Alert }) {
    return (
        <li
            className={`border-l-4 bg-gray-50 px-4 py-3 text-sm dark:bg-gray-900 ${BAR[alert.level]}`}
            data-testid={testId(`alert-${alert.key}`)}
            data-level={alert.level}
        >
            <div className="flex flex-wrap items-start justify-between gap-3">
                <p className="font-medium">{alert.message}</p>
                {alert.fixUrl && alert.fixLabel ? (
                    <a
                        href={alert.fixUrl}
                        className="inline-block min-h-6 text-brand-700 underline dark:text-brand-300"
                        data-testid={testId(`fix-${alert.key}`)}
                    >
                        {alert.fixLabel}
                    </a>
                ) : null}
            </div>
            {alert.detail ? (
                <p className="mt-1 text-xs text-gray-600 dark:text-gray-400" lang="en">
                    {alert.detail}
                </p>
            ) : null}
            {alert.level !== 'ok' && alert.items.length > 0 ? (
                <ul className="mt-1 list-disc pl-5 text-xs break-all text-gray-600 dark:text-gray-400">
                    {alert.items.map((item) => (
                        <li key={item}>{item}</li>
                    ))}
                </ul>
            ) : null}
        </li>
    );
}
