/**
 * Trusted keys (`core::extension/Keys`): the publisher keys packages must be signed with; administrators add a
 * key or revoke one.
 *
 * AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
 * @aidlc-unit plugin-manager
 * @aidlc-story US-plugin-manager-package-integrity
 * @aidlc-adr ADR-plugin-manager-package-signature-checksum
 * @aidlc-adr ADR-plugin-manager-marketplace-publisher-identity
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Badge, Card, EmptyState } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { TextField } from '../../components/form';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

type TrustedKey = { id: string; public_key_text: string; label: string; revoked: boolean; source: string };

/** Trusted keys page. */
export default function Keys({ keys }: { keys: TrustedKey[] }) {
    const t = useT();
    const { app, errors } = usePage<AdminSharedProps & { errors: Record<string, string> }>().props;
    const url = adminUrl('/extension/keys', app.adminPrefix);
    const form = useForm({ public_key: '', label: '', current_password: '' });
    const [revoking, setRevoking] = useState<TrustedKey | null>(null);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            onError: () => form.setData('current_password', ''),
        });
    };
    const revoke = (id: string) =>
        router.post(`${url}/revoke`, { id }, { preserveScroll: true, onFinish: () => setRevoking(null) });
    return (
        <AdminLayout titleKey="plugin.manager.keys">
            <Card title={t('plugin.manager.key_add')} testId="plugin-manager-keys-add">
                <form onSubmit={submit} className="grid gap-4 sm:grid-cols-2" noValidate>
                    <TextField
                        label={t('plugin.manager.key_public')}
                        name="public_key"
                        value={form.data.public_key}
                        error={form.errors.public_key}
                        onChange={(value) => form.setData('public_key', value)}
                        testId="plugin-manager-keys-public-key"
                    />
                    <TextField
                        label={t('plugin.manager.key_label')}
                        name="label"
                        value={form.data.label}
                        error={form.errors.label}
                        onChange={(value) => form.setData('label', value)}
                        testId="plugin-manager-keys-label"
                    />
                    <div className="space-y-1">
                        <TextField
                            label={t('admin.user.password_current')}
                            name="current_password"
                            type="password"
                            value={form.data.current_password}
                            error={form.errors.current_password}
                            onChange={(value) => form.setData('current_password', value)}
                            autoComplete="current-password"
                            testId="plugin-manager-keys-password"
                        />
                        <p className="text-xs text-gray-500 dark:text-gray-400">
                            {t('plugin.manager.key_password_hint')}
                        </p>
                    </div>
                    <div className="flex justify-end md:col-span-2">
                        <Button type="submit" busy={form.processing} testId="plugin-manager-keys-submit">
                            {t('plugin.manager.key_add')}
                        </Button>
                    </div>
                </form>
            </Card>
            <Card title={t('plugin.manager.keys')} testId="plugin-manager-keys-list">
                {errors.id ? (
                    <p
                        className="mb-3 text-sm text-red-600 dark:text-red-400"
                        role="alert"
                        data-testid="plugin-manager-keys-error"
                    >
                        {errors.id}
                    </p>
                ) : null}
                {keys.length === 0 ? (
                    <EmptyState message={t('plugin.manager.key_empty')} testId="plugin-manager-keys-empty" />
                ) : (
                    <div className="-mx-4 overflow-x-auto">
                        <table className="stack-table">
                            <thead>
                                <tr>
                                    <th>{t('plugin.manager.key_id')}</th>
                                    <th>{t('plugin.manager.key_label')}</th>
                                    <th>{t('plugin.manager.key_source')}</th>
                                    <th />
                                </tr>
                            </thead>
                            <tbody>
                                {keys.map((key) => (
                                    <tr key={key.id} data-testid="plugin-manager-keys-row" data-key-id={key.id}>
                                        <td className="font-mono text-xs">{key.id}</td>
                                        <td data-label={t('plugin.manager.key_label')}>{key.label}</td>
                                        <td data-label={t('plugin.manager.key_source')}>
                                            {t(`plugin.manager.key_source_${key.source}`)}
                                        </td>
                                        <td className="end">
                                            {key.revoked ? (
                                                <Badge tone="idle">{t('plugin.manager.key_revoked')}</Badge>
                                            ) : (
                                                <Button
                                                    variant="danger"
                                                    size="sm"
                                                    testId="plugin-manager-keys-revoke"
                                                    onClick={() => setRevoking(key)}
                                                >
                                                    {t('plugin.manager.key_revoke')}
                                                </Button>
                                            )}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </Card>
            <ConfirmDialog
                open={revoking !== null}
                message={t(
                    revoking?.source === 'marketplace' ? 'plugin.manager.key_block_confirm' : 'plugin.manager.confirm',
                )}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                testId="plugin-manager-keys-confirm"
                onConfirm={() => revoking && revoke(revoking.id)}
                onCancel={() => setRevoking(null)}
            />
        </AdminLayout>
    );
}
