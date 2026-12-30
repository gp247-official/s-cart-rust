/**
 * The list half of a list/form screen (ADR-admin-shell-list-form-protocol): search box, sortable table with row
 * selection and the open row, pager, and the confirmed deletion of the selected rows. The state lives in the query
 * string, so a deletion comes back to the same keyword, order and page.
 *
 * AI-DLC: unit rbac · story US-RBAC-003
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-003
 * @aidlc-adr ADR-admin-shell-list-form-protocol
 */

import { router, usePage } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';
import { useT } from '../lib/i18n';
import { postedListState, type ListState, type PagedRows } from '../lib/list';
import { Button } from './Button';
import { Card, EmptyState } from './Card';
import { ConfirmDialog } from './ConfirmDialog';
import { Icon } from './Icon';
import { DataTable, Pagination, SearchBox, type RowKey, type TableColumn } from './DataTable';

/** Navigation of a list screen, from `useListState`. */
export type ListNavigation = {
    search: (keyword: string) => void;
    sort: (column: string) => void;
    page: (page: number, lastPage: number) => void;
    open: (id: number | string | null) => void;
};

type ListPanelProps<T> = {
    /** Heading of the card; left out when the screen shows nothing but the list. */
    title?: string;
    url: string;
    rows: PagedRows<T>;
    list: ListState;
    columns: TableColumn<T>[];
    rowKey: (row: T) => RowKey;
    searchHint: string;
    noResult: string;
    editingId: RowKey | null;
    nav: ListNavigation;
    /** Address of the screen of a row; without it the row opens in the form beside the list. */
    rowUrl?: (row: T) => string;
    actions?: ReactNode;
    /** Further filters, under the search box. */
    filters?: ReactNode;
    /** Question of the deletion dialog when the screen must say more than the shared one. */
    deleteMessage?: string;
    testId: (element: string) => string;
};

/** List card with search, table, pager and deletion. */
export function ListPanel<T>(props: ListPanelProps<T>) {
    const { title, url, rows, list, columns, rowKey, searchHint, noResult, editingId, nav, actions, testId } = props;
    const { deleteMessage, filters, rowUrl } = props;
    const t = useT();
    const errors = usePage().props.errors as Partial<Record<string, string>> | undefined;
    // WHY: a selection belongs to the rows it was made on; once the rows change (search, page, delete) it is
    // dropped, so a delete never targets rows the administrator can no longer see.
    const rowIds = rows.data.map((row) => String(rowKey(row))).join(',');
    const [selection, setSelection] = useState<{ rows: string; ids: RowKey[] }>({ rows: rowIds, ids: [] });
    const selected = selection.rows === rowIds ? selection.ids : [];
    const setSelected = (ids: RowKey[]) => setSelection({ rows: rowIds, ids });
    const [confirming, setConfirming] = useState(false);
    const [deleting, setDeleting] = useState(false);

    const deleteSelected = () =>
        router.post(
            `${url}/delete`,
            { ids: selected, edit: editingId, list: postedListState(list) },
            {
                preserveScroll: true,
                onStart: () => setDeleting(true),
                onSuccess: () => setSelected([]),
                onFinish: () => {
                    setDeleting(false);
                    setConfirming(false);
                },
            },
        );

    return (
        <Card
            title={title}
            flush
            testId={testId('list')}
            actions={
                actions || selected.length > 0 ? (
                    <div className="ml-auto flex flex-wrap gap-2">
                        {actions}
                        {selected.length > 0 ? (
                            <Button
                                variant="danger"
                                size="sm"
                                onClick={() => setConfirming(true)}
                                testId={testId('delete')}
                            >
                                <Icon name="trash" className="size-4" />
                                {t('action.delete')} ({selected.length})
                            </Button>
                        ) : null}
                    </div>
                ) : null
            }
        >
            {errors?.ids ? (
                <p
                    role="alert"
                    className="px-4 pt-3 text-sm text-red-600 dark:text-red-400"
                    data-testid={testId('delete-error')}
                >
                    {errors.ids}
                </p>
            ) : null}
            <div className="space-y-3 p-4 pb-3">
                <SearchBox
                    value={list.q}
                    placeholder={t('action.search')}
                    hint={searchHint}
                    searchLabel={t('action.search')}
                    clearLabel={t('admin.search.clear')}
                    onSearch={nav.search}
                    testId={testId('search')}
                />
                {filters}
            </div>
            {rows.data.length === 0 ? (
                <EmptyState message={noResult} testId={testId('empty')} />
            ) : (
                <DataTable
                    columns={columns}
                    rows={rows.data}
                    rowKey={rowKey}
                    sort={list.sort}
                    dir={list.dir}
                    onSort={nav.sort}
                    selected={selected}
                    onSelect={setSelected}
                    activeKey={editingId}
                    onOpen={(row) => nav.open(rowKey(row))}
                    rowUrl={rowUrl}
                    selectLabel={t('action.select_item')}
                    testId={testId('table')}
                />
            )}
            <Pagination
                page={rows}
                perPageLabel={t('admin.per_page')}
                onPage={(next) => nav.page(next, rows.last_page ?? next)}
                testId={testId('pager')}
            />
            <ConfirmDialog
                open={confirming}
                message={deleteMessage ?? t('action.delete_confirm')}
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={deleting}
                onConfirm={() => !deleting && deleteSelected()}
                onCancel={() => setConfirming(false)}
                testId={testId('delete-dialog')}
            />
        </Card>
    );
}
