/**
 * Admin dashboard (`core::Dashboard`): a welcome line with the GP247 version, then the widgets every installed
 * crate registered and the administrator may open, laid out on a 12-column grid.
 *
 * AI-DLC: unit admin-shell · story US-AUI-005
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-005
 * @aidlc-story US-UI-009
 * @aidlc-story US-admin-shell-plugin-ui-slots
 */

import { usePage } from '@inertiajs/react';
import WidgetSlot from '../components/WidgetSlot';
import AdminLayout from '../layouts/AdminLayout';
import { useT } from '../lib/i18n';
import type { AdminSharedProps, DashboardWidget } from '../lib/types';
import { widgetSpan } from '../lib/widgets';

type DashboardProps = { widgets: DashboardWidget[] };

/** Dashboard page. */
export default function Dashboard({ widgets }: DashboardProps) {
    const t = useT();
    const { app } = usePage<AdminSharedProps>().props;
    return (
        <AdminLayout
            titleKey="admin.dashboard"
            summary={
                <p className="text-sm text-gray-600 dark:text-gray-300" data-testid="admin-shell-dashboard-welcome">
                    {t('admin.home_welcome')} {t('admin.home_welcome_version', { version: app.version ?? '' })}
                </p>
            }
        >
            <div data-testid="admin-shell-dashboard-page">
                <div className="grid grid-cols-12 gap-4" data-testid="admin-shell-dashboard-widgets">
                    {widgets.map((widget) => (
                        <section
                            key={widget.key}
                            className={`min-w-0 ${widgetSpan(widget.width)}`}
                            data-testid="admin-shell-dashboard-widget"
                            data-widget={widget.key}
                        >
                            <WidgetSlot component={widget.component} widget={widget.key} />
                        </section>
                    ))}
                </div>
            </div>
        </AdminLayout>
    );
}
