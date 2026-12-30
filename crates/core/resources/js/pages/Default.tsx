/**
 * Landing page (`core::Default`) of an administrator who may not see the dashboard: a welcome line inside the
 * admin shell, whose sidebar lists the screens they may open (S-Cart PHP `admin.default`).
 *
 * AI-DLC: unit rbac · story US-RBAC-001
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-001
 */

import AdminLayout from '../layouts/AdminLayout';
import { useT } from '../lib/i18n';

/** Landing page. */
export default function Default() {
    return (
        <AdminLayout titleKey="admin.welcome_dasdboard">
            <Welcome />
        </AdminLayout>
    );
}

function Welcome() {
    const t = useT();
    return (
        <section
            className="rounded-lg border border-gray-200 bg-white p-6 text-gray-700 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200"
            data-testid="rbac-default-page"
        >
            <p>{t('admin.welcome_dasdboard')}</p>
        </section>
    );
}
