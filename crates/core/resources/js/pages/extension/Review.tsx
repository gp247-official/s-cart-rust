/**
 * Review of a version waiting for approval (`core::extension/Review`): the permissions and external addresses
 * it asks for, against what the running version had; approving sends back the hash of what was shown, so a
 * package replaced in between is refused.
 *
 * AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
 * @aidlc-unit plugin-manager
 * @aidlc-story US-plugin-manager-extension-tiers
 * @aidlc-adr ADR-plugin-manager-declared-permission-approval
 */

import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

type ReviewProps = {
    type: string;
    /** Key of the extension (React keeps the name `key` for itself). */
    extension: string;
    tier: string;
    version: string;
    activeVersion: string | null;
    permissions: string[];
    origins: string[];
    approved: string[];
    hash: string;
};

/** Review page. */
export default function Review(props: ReviewProps) {
    const t = useT();
    const { app, errors } = usePage<AdminSharedProps & { errors: Record<string, string> }>().props;
    const [busy, setBusy] = useState(false);
    const base = adminUrl(`/extension/${props.type}/${encodeURIComponent(props.extension)}`, app.adminPrefix);
    const post = (action: 'approve' | 'reject') => {
        setBusy(true);
        router.post(`${base}/${action}`, action === 'approve' ? { hash: props.hash } : {}, {
            onFinish: () => setBusy(false),
        });
    };
    return (
        <AdminLayout titleKey="plugin.manager.review">
            <Card
                title={t('plugin.manager.review_title', { key: props.extension, version: props.version })}
                hint={t(`plugin.tier.${props.tier}.limits`)}
                testId="plugin-manager-review"
            >
                {errors.action ? (
                    <p
                        className="mb-3 rounded bg-red-50 dark:bg-red-950 p-3 text-sm text-red-700 dark:text-red-300"
                        role="alert"
                        data-testid="plugin-manager-review-error"
                    >
                        {errors.action}
                    </p>
                ) : null}
                <h3 className="font-semibold">{t('plugin.manager.permissions')}</h3>
                {props.permissions.length === 0 ? (
                    <p
                        className="text-sm text-gray-500 dark:text-gray-400"
                        data-testid="plugin-manager-review-no-permissions"
                    >
                        {t('plugin.manager.no_permissions')}
                    </p>
                ) : (
                    <ul className="mb-4 list-disc pl-6 text-sm" data-testid="plugin-manager-review-permissions">
                        {props.permissions.map((name) => (
                            <li key={name} data-permission={name}>
                                {t(`plugin.permission.${name}`)}{' '}
                                <code className="text-xs text-gray-500 dark:text-gray-400">{name}</code>
                                {props.approved.includes(name) ? null : (
                                    <span className="ml-2 rounded bg-amber-100 dark:bg-amber-900 px-1 text-xs text-amber-800 dark:text-amber-200">
                                        new
                                    </span>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
                {props.origins.length > 0 ? (
                    <>
                        <h3 className="font-semibold">{t('plugin.manager.origins')}</h3>
                        <ul
                            className="mb-4 list-disc pl-6 font-mono text-sm"
                            data-testid="plugin-manager-review-origins"
                        >
                            {props.origins.map((origin) => (
                                <li key={origin}>{origin}</li>
                            ))}
                        </ul>
                    </>
                ) : null}
                <div className="mt-4 flex gap-2">
                    <Button busy={busy} testId="plugin-manager-review-approve" onClick={() => post('approve')}>
                        {t('plugin.manager.approve')}
                    </Button>
                    <Button
                        variant="danger"
                        busy={busy}
                        testId="plugin-manager-review-reject"
                        onClick={() => post('reject')}
                    >
                        {t('plugin.manager.reject')}
                    </Button>
                </div>
            </Card>
        </AdminLayout>
    );
}
