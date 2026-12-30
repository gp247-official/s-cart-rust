/**
 * Header widget `core::AlertCount`: the way to the system alerts, with the number of critical ones. It shows what the
 * server last counted; no check runs for it.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-system-alerts
 * @aidlc-adr ADR-admin-shell-alerts-from-health-checks
 */

import { Link, usePage } from '@inertiajs/react';
import { Icon } from '../components/Icon';
import { countBadge } from '../lib/alerts';
import { useT } from '../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../lib/types';

/** The link. */
export default function AlertCount() {
    const t = useT();
    const { app, criticalAlerts } = usePage<AdminSharedProps>().props;
    if (!criticalAlerts) {
        return null;
    }
    const badge = countBadge(criticalAlerts.count);
    const unknown = criticalAlerts.count === null;
    const title = t('admin.alerts.title');
    const state = unknown ? t('admin.alerts.count_unknown') : t('admin.alerts.count_critical', { count: badge ?? '0' });
    const name = badge ? `${title}: ${state}` : title;
    return (
        <Link
            href={adminUrl('/system_alerts', app.adminPrefix)}
            className="relative inline-flex size-11 items-center justify-center rounded-md hover:bg-gray-100 dark:hover:bg-gray-700"
            aria-label={name}
            title={name}
            data-testid="admin-shell-alert-count"
        >
            <Icon name="shield" />
            {badge ? (
                <span
                    className={`absolute top-0.5 right-0 min-w-4.5 rounded-full px-1 text-center text-xs font-semibold text-white ${unknown ? 'bg-gray-500' : 'bg-red-600'}`}
                    data-testid="admin-shell-alert-count-badge"
                >
                    {badge}
                </span>
            ) : null}
        </Link>
    );
}
