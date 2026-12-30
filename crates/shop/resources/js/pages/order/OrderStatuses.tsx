/**
 * Status lists (`shop::order/OrderStatuses`, US-SADM-003): order, payment or shipping statuses — rename, add, delete;
 * the ids the shop relies on cannot be deleted (the server refuses anyway).
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-adr ADR-shop-admin-order-lifecycle-guards
 */

import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { Input } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';

type Props = { kind: string; rows: [number, string][]; protected: number[]; readOnly: boolean };

/** Status list page. */
export default function OrderStatusesPage({ kind, rows, protected: kept, readOnly }: Props) {
    const t = useT();
    const url = window.location.pathname;
    const canWrite = useCan('POST', url) && !readOnly;
    const errors = (usePage().props.errors ?? {}) as FieldErrors;
    const [names, setNames] = useState<Record<number, string>>({});
    const [added, setAdded] = useState('');
    const test = `shop-admin-${kind.replace('_', '-')}`;
    // Names being typed, by id; a row without one shows its stored name.
    const post = (data: Record<string, unknown>, onSuccess?: () => void) =>
        router.post(url, data as Record<string, string>, { preserveScroll: true, onSuccess });
    return (
        <AdminLayout titleKey={`admin.menu_titles.${kind}`}>
            <Card testId={test}>
                {errors.id || errors.name ? (
                    <p className="mb-2 text-sm text-red-600 dark:text-red-400" role="alert">
                        {errors.id ?? errors.name}
                    </p>
                ) : null}
                <ul className="space-y-2">
                    {rows.map(([id, stored]) => (
                        <li key={id} className="flex items-center gap-2" data-testid={`${test}-row`}>
                            <span className="w-8 text-gray-500 dark:text-gray-400">{id}</span>
                            <Input
                                id={`status-${id}`}
                                aria-label={`${t('admin.order.status')} ${id}`}
                                value={names[id] ?? stored}
                                onChange={(name) => setNames({ ...names, [id]: name })}
                                disabled={!canWrite}
                                testId={`${test}-name`}
                            />
                            {canWrite ? (
                                <>
                                    <Button
                                        variant="secondary"
                                        onClick={() => post({ id, name: names[id] ?? stored })}
                                        testId={`${test}-save`}
                                    >
                                        {t('action.save')}
                                    </Button>
                                    {kept.includes(id) ? null : (
                                        <Button
                                            variant="danger"
                                            onClick={() => post({ id, delete: true })}
                                            testId={`${test}-delete`}
                                        >
                                            {t('action.delete')}
                                        </Button>
                                    )}
                                </>
                            ) : null}
                        </li>
                    ))}
                </ul>
                {canWrite ? (
                    <div className="mt-4 flex gap-2">
                        <Input
                            id="status-new"
                            aria-label={t('admin.order.add_new')}
                            value={added}
                            onChange={setAdded}
                            testId={`${test}-new`}
                        />
                        <Button
                            className="shrink-0"
                            onClick={() => post({ name: added }, () => setAdded(''))}
                            testId={`${test}-add`}
                        >
                            {t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </Card>
        </AdminLayout>
    );
}
