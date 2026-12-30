/**
 * Refusal page (`core::Deny`): the admin shell with the screen the administrator may not open, answered with
 * `403` (ADR-rbac-admin-route-fence). The sidebar still lists what they may open.
 *
 * AI-DLC: unit rbac · story US-RBAC-001
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-001
 */

import AdminLayout from '../layouts/AdminLayout';
import { useT } from '../lib/i18n';

type DenyProps = { path: string | null; method: string | null };

/** Refusal page. */
export default function Deny({ path, method }: DenyProps) {
    return (
        <AdminLayout titleKey="admin.deny">
            <Refusal path={path} method={method} />
        </AdminLayout>
    );
}

function Refusal({ path, method }: DenyProps) {
    const t = useT();
    return (
        <section
            className="space-y-2 rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800"
            data-testid="rbac-deny-page"
        >
            <p className="text-5xl font-bold text-brand-600 dark:text-brand-300">403</p>
            <p className="text-gray-700 dark:text-gray-200">{t('admin.deny_msg')}</p>
            {path !== null && (
                <p className="font-mono text-sm text-gray-500 dark:text-gray-400" data-testid="rbac-deny-request">
                    {method} {path}
                </p>
            )}
        </section>
    );
}
