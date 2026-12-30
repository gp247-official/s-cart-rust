/**
 * Orders list (`shop::order/Orders`, US-SADM-003): search by id, email or name, filter by status and creation date,
 * totals in each order's own currency. The server limits the list to the administrator's stores.
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-story US-SADM-order-currency-display
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button, ButtonLink } from '@gp247-core/components/Button';
import { Badge } from '@gp247-core/components/Card';
import { type TableColumn } from '@gp247-core/components/DataTable';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { ListPanel } from '@gp247-core/components/ListPanel';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { listQuery, onPage, searchFor, sortBy, type ListState, type PagedRows } from '@gp247-core/lib/list';
import { statusName } from '../../order/history';
import { orderTone, paymentTone, shippingTone } from '../../order/steps';

/** An order of the list. */
type OrderRow = {
    id: string;
    name: string;
    email: string | null;
    address: string;
    total: string;
    currency: string;
    paymentStatus: number;
    shippingStatus: number;
    status: number;
    storeId: string;
    createdAt: string;
};

type Filters = { status: number | null; from: string | null; to: string | null };

type OrdersProps = {
    rows: PagedRows<OrderRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    filters: Filters;
    statuses: [number, string][];
    paymentStatuses: [number, string][];
    shippingStatuses: [number, string][];
    /** Stores of a multi-store site, to the root administrator. */
    stores: { value: string; label: string }[] | null;
};

const testId = (element: string) => `shop-admin-order-list-${element}`;

/** Query of the list with its filters. */
export function orderQuery(state: ListState, filters: Filters): Record<string, string> {
    const query = listQuery(state);
    if (filters.status) query.status = String(filters.status);
    if (filters.from) query.from = filters.from;
    if (filters.to) query.to = filters.to;
    return query;
}

/** Orders list page. */
export default function OrdersPage(props: OrdersProps) {
    const { rows, list, columns, searchHint, noResult, filters, statuses, paymentStatuses, shippingStatuses, stores } =
        props;
    const t = useT();
    const url = window.location.pathname;
    const canCreate = useCan('POST', `${url}/create`);
    const [draft, setDraft] = useState<Filters>(filters);
    const visit = (state: ListState, nextFilters: Filters = filters) =>
        router.get(url, orderQuery(state, nextFilters), { preserveScroll: true, preserveState: true, replace: true });
    const nav = {
        search: (keyword: string) => visit(searchFor(list, keyword)),
        sort: (column: string) => visit(sortBy(list, column)),
        page: (page: number, lastPage: number) => visit(onPage(list, page, lastPage)),
        open: (id: number | string | null) => (id === null ? undefined : router.visit(`${url}/detail/${id}`)),
    };
    const tableColumns: TableColumn<OrderRow>[] = columns
        // The email stands under the name of the customer.
        .filter((column) => column.key !== 'email')
        .map((column) => ({
            ...column,
            end: column.key === 'total',
            render: (row: OrderRow) => {
                switch (column.key) {
                    case 'id':
                        return (
                            <span className="block min-w-40 wrap-anywhere" data-testid={testId('detail')}>
                                {row.id}
                            </span>
                        );
                    case 'first_name':
                        return (
                            <span>
                                {row.name}
                                {stores ? (
                                    <span
                                        className="ml-1 rounded bg-gray-100 dark:bg-gray-700 px-1 text-xs text-gray-600 dark:text-gray-300"
                                        data-testid={testId('store')}
                                    >
                                        {stores.find((store) => store.value === row.storeId)?.label ?? row.storeId}
                                    </span>
                                ) : null}
                                {row.email ? (
                                    <span className="block text-xs text-gray-600 dark:text-gray-300">{row.email}</span>
                                ) : null}
                                {row.address ? (
                                    <span className="block text-xs text-gray-500 dark:text-gray-400">
                                        {row.address}
                                    </span>
                                ) : null}
                            </span>
                        );
                    case 'total':
                        return <span data-testid={testId('total')}>{row.total}</span>;
                    case 'payment_status':
                        return (
                            <Badge tone={paymentTone(row.paymentStatus)}>
                                {statusName(paymentStatuses, row.paymentStatus)}
                            </Badge>
                        );
                    case 'shipping_status':
                        return (
                            <Badge tone={shippingTone(row.shippingStatus)}>
                                {statusName(shippingStatuses, row.shippingStatus)}
                            </Badge>
                        );
                    case 'status':
                        return <Badge tone={orderTone(row.status)}>{statusName(statuses, row.status)}</Badge>;
                    default:
                        return row.createdAt;
                }
            },
        }));

    return (
        <AdminLayout
            titleKey="admin.menu_titles.order"
            actions={
                canCreate ? (
                    <ButtonLink variant="primary" href={`${url}/create`} testId={testId('create')}>
                        <Icon name="plus" className="size-4" />
                        {t('admin.order.add_new_title')}
                    </ButtonLink>
                ) : null
            }
        >
            <ListPanel
                url={url}
                rows={rows}
                list={list}
                columns={tableColumns}
                rowKey={(row) => row.id}
                rowUrl={(row) => `${url}/detail/${row.id}`}
                searchHint={searchHint}
                noResult={noResult}
                editingId={null}
                nav={nav}
                filters={
                    <form
                        className="grid grid-cols-2 gap-3 *:first:col-span-2 *:last:col-span-2 sm:grid-cols-[minmax(0,2fr)_minmax(0,1fr)_minmax(0,1fr)_auto] sm:items-end sm:*:first:col-span-1 sm:*:last:col-span-1"
                        onSubmit={(event) => {
                            event.preventDefault();
                            visit({ ...list, page: 1 }, draft);
                        }}
                        data-testid={testId('filters')}
                    >
                        <FormField
                            id="order-filter-status"
                            label={t('order.order_status')}
                            testId={testId('filter-status')}
                        >
                            <Select
                                id="order-filter-status"
                                value={draft.status ? String(draft.status) : ''}
                                options={[
                                    { value: '', label: t('admin.order.any_status') },
                                    ...statuses.map(([id, name]) => ({ value: String(id), label: name })),
                                ]}
                                onChange={(value) => setDraft({ ...draft, status: value ? Number(value) : null })}
                                testId={testId('filter-status')}
                            />
                        </FormField>
                        <FormField id="order-filter-from" label={t('action.from')} testId={testId('filter-from')}>
                            <Input
                                id="order-filter-from"
                                type="date"
                                value={draft.from ?? ''}
                                onChange={(value) => setDraft({ ...draft, from: value || null })}
                                testId={testId('filter-from')}
                            />
                        </FormField>
                        <FormField id="order-filter-to" label={t('action.to')} testId={testId('filter-to')}>
                            <Input
                                id="order-filter-to"
                                type="date"
                                value={draft.to ?? ''}
                                onChange={(value) => setDraft({ ...draft, to: value || null })}
                                testId={testId('filter-to')}
                            />
                        </FormField>
                        <Button type="submit" variant="secondary" testId={testId('filter-apply')}>
                            {t('action.filter')}
                        </Button>
                    </form>
                }
                testId={testId}
            />
        </AdminLayout>
    );
}
