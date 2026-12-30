/**
 * "Performance & cache" (`core::system/CacheConfig`): where the cache lives and whether it answers, and the buttons
 * having the data of each crate read again. Nothing here empties the whole cache.
 *
 * AI-DLC: unit admin-shell · story US-AUI-performance-cache-screen
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-performance-cache-screen
 * @aidlc-story US-AUI-cache-config-hardening
 */

import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import AdminLayout from '../../layouts/AdminLayout';
import type { AlertLevel } from '../../lib/alerts';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import type { FieldErrors } from '../../lib/types';

type CacheConfigProps = {
    driver: string;
    statuses: { key: string; level: AlertLevel; message: string; detail: string | null }[];
    actions: { key: string; label: string; hint: string }[];
};

const testId = (element: string) => `admin-shell-cache-config-${element}`;

/** Colour of a state. */
const TONE: Record<AlertLevel, string> = {
    critical: 'text-red-700 dark:text-red-400',
    warning: 'text-amber-700 dark:text-amber-400',
    info: 'text-gray-700 dark:text-gray-300',
    unchecked: 'text-gray-700 dark:text-gray-300',
    ok: 'text-green-700 dark:text-green-400',
};

/** The screen. */
export default function CacheConfigPage({ driver, statuses, actions }: CacheConfigProps) {
    const t = useT();
    const url = window.location.pathname;
    const canRun = useCan('POST', `${url}/run`);
    const errors = (usePage().props.errors ?? {}) as FieldErrors;
    const [asked, setAsked] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const run = () =>
        router.post(
            `${url}/run`,
            { action: asked },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => {
                    setBusy(false);
                    setAsked(null);
                },
            },
        );
    return (
        <AdminLayout titleKey="admin.cache.title">
            <Card title={t('admin.cache.status_title')} testId={testId('status')}>
                <dl className="space-y-2 text-sm">
                    <div className="flex gap-2">
                        <dt className="font-medium">{t('admin.cache.status_driver')}:</dt>
                        <dd data-testid={testId('driver')}>{driver}</dd>
                    </div>
                    {statuses.map((status) => (
                        <div key={status.key} data-testid={testId(`status-${status.key}`)} data-level={status.level}>
                            <dt className="sr-only">{status.key}</dt>
                            <dd className={TONE[status.level]}>
                                <span aria-hidden="true">{status.level === 'ok' ? '✓' : '!'}</span> {status.message}
                                {status.detail && status.detail !== status.message ? (
                                    <span className="block text-xs text-gray-500 dark:text-gray-400" lang="en">
                                        {status.detail}
                                    </span>
                                ) : null}
                            </dd>
                        </div>
                    ))}
                </dl>
            </Card>
            <Card title={t('admin.cache.actions_title')} testId={testId('actions')}>
                {errors.action ? (
                    <p
                        role="alert"
                        className="mb-3 text-sm text-red-600 dark:text-red-400"
                        data-testid={testId('error')}
                    >
                        {errors.action}
                    </p>
                ) : null}
                <ul className="divide-y divide-gray-100 dark:divide-gray-700">
                    {actions.map((action) => (
                        <li key={action.key} className="flex items-center justify-between gap-4 py-3 text-sm">
                            <div>
                                <p className="font-medium">{action.label}</p>
                                <p className="text-gray-500 dark:text-gray-400">{action.hint}</p>
                            </div>
                            {canRun ? (
                                <Button
                                    variant="secondary"
                                    onClick={() => setAsked(action.key)}
                                    aria-label={`${t('admin.cache.action_run')}: ${action.label}`}
                                    testId={testId(`run-${action.key}`)}
                                >
                                    {t('admin.cache.action_run')}
                                </Button>
                            ) : null}
                        </li>
                    ))}
                </ul>
            </Card>
            <Card title={t('admin.cache.guide_redis')} testId={testId('guide')}>
                <p className="text-sm text-gray-600 dark:text-gray-300">{t('admin.cache.guide_vps')}</p>
            </Card>
            <ConfirmDialog
                open={asked !== null}
                message={t('admin.cache.action_confirm')}
                confirmLabel={t('admin.cache.action_run')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() => !busy && run()}
                onCancel={() => setAsked(null)}
                testId={testId('confirm')}
            />
        </AdminLayout>
    );
}
