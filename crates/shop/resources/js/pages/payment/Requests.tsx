/**
 * Payment requests (`shop::payment/Requests`, S-Cart PHP `PaymentRequestManager` list): requests to collect or pay
 * out, filtered by direction, status (expired included) and purpose, searched by party, e-mail, description or #id.
 *
 * AI-DLC: unit payment-request · story US-payment-request-admin-screen
 * @aidlc-unit payment-request
 * @aidlc-story US-payment-request-admin-screen
 * @aidlc-adr ADR-payment-request-admin-and-pay-page
 */

import { Link, router } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button, ButtonLink } from '@gp247-core/components/Button';
import { Icon } from '@gp247-core/components/Icon';
import { Badge, Card, EmptyState } from '@gp247-core/components/Card';
import { requestTone } from '../../order/steps';
import { Pagination } from '@gp247-core/components/DataTable';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import type { Paginated } from '@gp247-core/lib/list';
import { shortTime } from '../../payment/time';

/** A request of the list. */
type Item = {
    id: number;
    direction: 'in' | 'out';
    amount: string;
    settledAmount: string;
    currency: string;
    partyName: string | null;
    storeId: string;
    expiresAt: string | null;
    createdAt: string | null;
    displayStatus: string;
    purposeLabel: string;
    creator: string | null;
    url: string;
};

type RequestsProps = {
    rows: Paginated<Item>;
    filters: {
        q: string | null;
        direction: string | null;
        status: string | null;
        purpose: string | null;
        store: string | null;
    };
    purposes: { value: string; label: string }[];
    showStore: boolean;
    stores: { value: string; label: string }[] | null;
    urls: { index: string; create: string };
};

const TEST = 'payment-request';
const STATUSES = ['open', 'partially_settled', 'settled', 'cancelled', 'expired'];

/** Payment requests page. */
export default function RequestsPage({ rows, filters, purposes, showStore, stores, urls }: RequestsProps) {
    const t = useT();
    const [state, setState] = useState({
        q: filters.q ?? '',
        direction: filters.direction ?? '',
        status: filters.status ?? '',
        purpose: filters.purpose ?? '',
        store: filters.store ?? '',
    });
    const visit = (next: typeof state, page = 1) => {
        const query = Object.entries({ ...next, page: String(page) }).filter(([, v]) => v !== '' && v !== '1');
        router.get(urls.index, Object.fromEntries(query), { preserveState: true });
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        visit(state);
    };
    const all = { value: '', label: t('admin.payment_request.all') };
    return (
        <AdminLayout
            titleKey="admin.payment_request.title"
            actions={
                <ButtonLink variant="primary" href={urls.create} testId={`${TEST}-create`}>
                    <Icon name="plus" className="size-4" />
                    {t('admin.payment_request.new')}
                </ButtonLink>
            }
        >
            <Card testId={`${TEST}-list`}>
                <form className="mb-4 grid gap-3 sm:grid-cols-3 sm:items-end lg:grid-cols-6" onSubmit={submit}>
                    <Input
                        id="pr-q"
                        aria-label={t('admin.payment_request.search')}
                        value={state.q}
                        placeholder={t('admin.payment_request.search')}
                        testId={`${TEST}-filter-q`}
                        onChange={(q) => setState({ ...state, q })}
                    />
                    <FormField
                        id="pr-direction"
                        label={t('admin.payment_request.direction')}
                        testId={`${TEST}-filter-direction`}
                    >
                        <Select
                            id="pr-direction"
                            value={state.direction}
                            options={[
                                all,
                                { value: 'in', label: t('admin.payment_request.direction_in') },
                                { value: 'out', label: t('admin.payment_request.direction_out') },
                            ]}
                            testId={`${TEST}-filter-direction`}
                            onChange={(direction) => setState({ ...state, direction })}
                        />
                    </FormField>
                    <FormField
                        id="pr-status"
                        label={t('admin.payment_request.status')}
                        testId={`${TEST}-filter-status`}
                    >
                        <Select
                            id="pr-status"
                            value={state.status}
                            options={[
                                all,
                                ...STATUSES.map((s) => ({ value: s, label: t(`admin.payment_request.status_${s}`) })),
                            ]}
                            testId={`${TEST}-filter-status`}
                            onChange={(status) => setState({ ...state, status })}
                        />
                    </FormField>
                    <FormField
                        id="pr-purpose"
                        label={t('admin.payment_request.purpose')}
                        testId={`${TEST}-filter-purpose`}
                    >
                        <Select
                            id="pr-purpose"
                            value={state.purpose}
                            options={[all, ...purposes]}
                            testId={`${TEST}-filter-purpose`}
                            onChange={(purpose) => setState({ ...state, purpose })}
                        />
                    </FormField>
                    {showStore && stores && (
                        <FormField
                            id="pr-store"
                            label={t('admin.payment_request.store')}
                            testId={`${TEST}-filter-store`}
                        >
                            <Select
                                id="pr-store"
                                value={state.store}
                                options={[all, ...stores]}
                                testId={`${TEST}-filter-store`}
                                onChange={(store) => setState({ ...state, store })}
                            />
                        </FormField>
                    )}
                    <Button type="submit" variant="secondary" testId={`${TEST}-filter-submit`}>
                        {t('action.search')}
                    </Button>
                </form>
                {rows.data.length === 0 ? (
                    <EmptyState message={t('admin.payment_request.no_result')} testId={`${TEST}-empty`} />
                ) : (
                    <div className="-mx-4 overflow-x-auto">
                        <table className="stack-table">
                            <thead>
                                <tr>
                                    <th>{t('admin.payment_request.id')}</th>
                                    <th>{t('admin.payment_request.direction')}</th>
                                    <th>{t('admin.payment_request.purpose')}</th>
                                    <th>{t('admin.payment_request.party_name')}</th>
                                    <th className="end">{t('admin.payment_request.amount')}</th>
                                    <th>{t('admin.payment_request.status')}</th>
                                    <th>{t('admin.payment_request.expires_at')}</th>
                                    {showStore && <th>{t('admin.payment_request.store')}</th>}
                                </tr>
                            </thead>
                            <tbody>
                                {rows.data.map((row) => (
                                    <tr
                                        key={row.id}

                                        data-testid={`${TEST}-list-item`}
                                    >
                                        <td>
                                            <Link
                                                href={row.url}
                                                className="font-medium text-brand-600 dark:text-brand-300"
                                            >
                                                #{row.id}
                                            </Link>
                                            <div
                                                className="text-xs text-gray-500 dark:text-gray-400"
                                                data-testid={`${TEST}-list-created`}
                                            >
                                                {shortTime(row.createdAt)}
                                            </div>
                                            <div
                                                className="text-xs text-gray-500 dark:text-gray-400"
                                                data-testid={`${TEST}-list-creator`}
                                            >
                                                {row.creator ?? ''}
                                            </div>
                                        </td>
                                        <td data-label={t('admin.payment_request.direction')}>
                                            {t(`admin.payment_request.direction_${row.direction}`)}
                                        </td>
                                        <td data-label={t('admin.payment_request.purpose')}>{row.purposeLabel}</td>
                                        <td data-label={t('admin.payment_request.party_name')}>
                                            {row.partyName ?? ''}
                                        </td>
                                        <td className="end" data-label={t('admin.payment_request.amount')}>
                                            {row.settledAmount} / {row.amount} {row.currency}
                                        </td>
                                        <td data-label={t('admin.payment_request.status')}>
                                            <Badge tone={requestTone(row.displayStatus)}>
                                                {t(`admin.payment_request.status_${row.displayStatus}`)}
                                            </Badge>
                                        </td>
                                        <td data-label={t('admin.payment_request.expires_at')}>
                                            {shortTime(row.expiresAt)}
                                        </td>
                                        {showStore && (
                                            <td data-label={t('admin.payment_request.store')}>{row.storeId}</td>
                                        )}
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <Pagination
                    page={rows}
                    perPageLabel=""
                    onPage={(page) => visit(state, page)}
                    testId={`${TEST}-pagination`}
                />
            </Card>
        </AdminLayout>
    );
}
