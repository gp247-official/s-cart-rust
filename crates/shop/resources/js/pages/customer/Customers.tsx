/**
 * Customers (`shop::customer/Customers`, US-SADM-004): the customers of the administrator's stores. A row opens the
 * customer's form page; selected customers can be deleted when they have no order.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-004
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-adr ADR-shop-admin-customer-write-service
 */

import { router } from '@inertiajs/react';
import { ButtonLink } from '@gp247-core/components/Button';
import { Badge } from '@gp247-core/components/Card';
import { type TableColumn } from '@gp247-core/components/DataTable';
import { Icon } from '@gp247-core/components/Icon';
import { ListPanel } from '@gp247-core/components/ListPanel';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { listQuery, onPage, searchFor, sortBy, type ListState, type Paginated } from '@gp247-core/lib/list';
import { fullName } from '../../customer/form';

/** A customer of the list. */
type CustomerRow = {
    id: string;
    firstName: string;
    lastName: string | null;
    email: string | null;
    address1: string | null;
    status: number;
    storeId: string;
};

type FieldState = { show: boolean; required: boolean };

type CustomersProps = {
    rows: Paginated<CustomerRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    fieldSet: { email: FieldState; lastName: FieldState };
    showStore: boolean;
};

const testId = (element: string) => `shop-admin-customer-${element}`;

/** Customers page. */
export default function CustomersPage({
    rows,
    list,
    columns,
    searchHint,
    noResult,
    fieldSet,
    showStore,
}: CustomersProps) {
    const t = useT();
    const url = window.location.pathname;
    const canWrite = useCan('POST', url);
    const visit = (state: ListState) =>
        router.get(url, listQuery(state), { preserveScroll: true, preserveState: true, replace: true });
    const nav = {
        search: (keyword: string) => visit(searchFor(list, keyword)),
        sort: (column: string) => visit(sortBy(list, column)),
        page: (page: number, lastPage: number) => visit(onPage(list, page, lastPage)),
        open: (id: number | string | null) => (id === null ? undefined : router.visit(`${url}/edit/${id}`)),
    };
    // The name first: it is what leads to the customer.
    const shown = [...columns]
        .filter(
            (column) =>
                (column.key !== 'email' || fieldSet.email.show) &&
                (column.key !== 'last_name' || fieldSet.lastName.show),
        )
        .sort((a, b) => Number(b.key === 'first_name') - Number(a.key === 'first_name'));
    const tableColumns: TableColumn<CustomerRow>[] = shown.map((column) => ({
        ...column,
        render: (row: CustomerRow) => {
            if (column.key === 'first_name') {
                return (
                    <span data-testid="admin-customer-list-edit">
                        {fieldSet.lastName.show ? row.firstName : fullName(row.firstName, row.lastName)}
                        {showStore ? (
                            <span className="ml-2 text-xs text-gray-500 dark:text-gray-400">{row.storeId}</span>
                        ) : null}
                    </span>
                );
            }
            if (column.key === 'last_name') {
                return row.lastName ?? '';
            }
            if (column.key === 'email') {
                return row.email ?? '';
            }
            if (column.key === 'address1') {
                return row.address1 ?? '';
            }
            if (column.key === 'status') {
                return (
                    <Badge tone={row.status === 1 ? 'done' : 'idle'}>
                        {t(row.status === 1 ? 'admin.on' : 'admin.off')}
                    </Badge>
                );
            }
            return '';
        },
    }));

    return (
        <AdminLayout
            titleKey="admin.menu_titles.customer"
            actions={
                canWrite ? (
                    <ButtonLink variant="primary" href={`${url}/create`} testId={testId('add')}>
                        <Icon name="plus" className="size-4" />
                        {t('admin.customer.add_new')}
                    </ButtonLink>
                ) : null
            }
        >
            <ListPanel
                url={url}
                rows={rows}
                list={list}
                columns={tableColumns.filter((column) => column.key !== 'created_at')}
                rowKey={(row) => row.id}
                searchHint={searchHint}
                noResult={noResult}
                editingId={null}
                nav={nav}
                rowUrl={(row) => `${url}/edit/${row.id}`}
                deleteMessage={t('admin.customer.delete_selected_confirm')}
                testId={testId}
            />
        </AdminLayout>
    );
}
