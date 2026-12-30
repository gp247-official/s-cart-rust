/**
 * "Log access" (`core::security/OperationLog`): who changed what in the admin area and what was refused, newest first.
 * Administrators open the submitted fields of a row and delete rows; other readers see who, when and how it ended.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-livewire-operation-log
 * @aidlc-adr ADR-admin-shell-operation-log-middleware
 */

import { router } from '@inertiajs/react';
import { Fragment, useState } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { Pagination, SearchBox } from '../../components/DataTable';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';
import { useListState, type ListState, type PagedRows } from '../../lib/list';
import { hasFields, resultColors, resultLabel } from '../../lib/operationLog';

type LogRow = {
    id: number;
    userId: string;
    username: string | null;
    method: string;
    path: string;
    result: string | null;
    reason: string | null;
    /** `null` when the reader is not an administrator. */
    data: unknown;
    ip: string;
    userAgent: string | null;
    createdAt: string;
};

type OperationLogProps = {
    rows: PagedRows<LogRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    administrator: boolean;
};

const testId = (element: string) => `admin-shell-operation-log-${element}`;

/** The screen. */
export default function OperationLogPage(props: OperationLogProps) {
    const { rows, list, columns, searchHint, noResult, administrator } = props;
    const t = useT();
    const url = window.location.pathname;
    const nav = useListState(url, list);
    // WHY keyed by the rows: a selection must never delete rows the administrator can no longer see.
    const shown = rows.data.map((row) => row.id).join(',');
    const [selection, setSelection] = useState<{ shown: string; ids: number[] }>({ shown, ids: [] });
    const selected = selection.shown === shown ? selection.ids : [];
    const select = (ids: number[]) => setSelection({ shown, ids });
    const [opened, setOpened] = useState<number | null>(null);
    const [confirming, setConfirming] = useState(false);
    const [deleting, setDeleting] = useState(false);

    const deleteSelected = () =>
        router.post(
            `${url}/delete`,
            { ids: selected },
            {
                preserveScroll: true,
                onStart: () => setDeleting(true),
                onSuccess: () => select([]),
                onFinish: () => {
                    setDeleting(false);
                    setConfirming(false);
                },
            },
        );
    const allSelected = rows.data.length > 0 && selected.length === rows.data.length;

    return (
        <AdminLayout titleKey="admin.menu_titles.operation_log">
            <Card
                title={t('admin.log.list')}
                hint={t(administrator ? 'admin.log.hint' : 'admin.log.hint_reader')}
                testId={testId('list')}
                actions={
                    selected.length > 0 ? (
                        <Button variant="danger" onClick={() => setConfirming(true)} testId={testId('delete')}>
                            {t('action.delete')} ({selected.length})
                        </Button>
                    ) : null
                }
            >
                <SearchBox
                    value={list.q}
                    placeholder={t('action.search')}
                    hint={searchHint}
                    searchLabel={t('action.search')}
                    clearLabel={t('admin.search.clear')}
                    onSearch={nav.search}
                    testId={testId('search')}
                />
                {rows.data.length === 0 ? (
                    <EmptyState message={noResult} testId={testId('empty')} />
                ) : (
                    <div className="mt-4 overflow-x-auto">
                        <table className="stack-table" data-testid={testId('table')}>
                            <thead>
                                <tr>
                                    {administrator ? (
                                        <th scope="col" className="w-8">
                                            <input
                                                type="checkbox"
                                                aria-label={t('admin.log.select_all')}
                                                checked={allSelected}
                                                onChange={() => select(allSelected ? [] : rows.data.map((r) => r.id))}
                                                data-testid={testId('select-all')}
                                            />
                                        </th>
                                    ) : null}
                                    {columns.map((column) => (
                                        <Heading key={column.key} column={column} list={list} onSort={nav.sort} />
                                    ))}
                                    <th scope="col" className="font-semibold">
                                        {t('admin.log.result')}
                                    </th>
                                    <th scope="col" />
                                </tr>
                            </thead>
                            <tbody>
                                {rows.data.map((row) => (
                                    <Fragment key={row.id}>
                                        <tr data-testid={testId('row')}>
                                            {administrator ? (
                                                <td>
                                                    <input
                                                        type="checkbox"
                                                        aria-label={`${t('action.select_item')} #${row.id}`}
                                                        checked={selected.includes(row.id)}
                                                        onChange={() =>
                                                            select(
                                                                selected.includes(row.id)
                                                                    ? selected.filter((id) => id !== row.id)
                                                                    : [...selected, row.id],
                                                            )
                                                        }
                                                        data-testid={testId('select')}
                                                    />
                                                </td>
                                            ) : null}
                                            <td>{row.createdAt}</td>
                                            <td data-label={columns[1]?.label}>
                                                {row.username ?? (
                                                    <span className="text-gray-500 dark:text-gray-400">
                                                        {row.userId}
                                                    </span>
                                                )}
                                            </td>
                                            <td data-label={columns[2]?.label}>{row.method}</td>
                                            <td data-label={columns[3]?.label} className="min-w-56 break-all">
                                                {row.path}
                                            </td>
                                            <td data-label={columns[4]?.label}>{row.ip}</td>
                                            <td data-label={t('admin.log.result')}>
                                                <Result result={row.result} />
                                            </td>
                                            <td className="end">
                                                <Button
                                                    variant="ghost"
                                                    onClick={() => setOpened(opened === row.id ? null : row.id)}
                                                    aria-expanded={opened === row.id}
                                                    aria-label={`${t('action.view')} #${row.id}`}
                                                    testId={testId('open')}
                                                >
                                                    {t('action.view')}
                                                </Button>
                                            </td>
                                        </tr>
                                        {opened === row.id ? (
                                            <tr data-testid={testId('detail')}>
                                                <td
                                                    colSpan={columns.length + (administrator ? 3 : 2)}
                                                    className="bg-gray-50 dark:bg-gray-900"
                                                >
                                                    <Detail row={row} administrator={administrator} />
                                                </td>
                                            </tr>
                                        ) : null}
                                    </Fragment>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <Pagination
                    page={rows}
                    perPageLabel={t('admin.per_page')}
                    onPage={(next) => nav.page(next, rows.last_page ?? next)}
                    testId={testId('pager')}
                />
            </Card>
            <ConfirmDialog
                open={confirming}
                message={t('admin.log.delete_confirm', { count: String(selected.length) })}
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={deleting}
                onConfirm={() => !deleting && deleteSelected()}
                onCancel={() => setConfirming(false)}
                testId={testId('delete-dialog')}
            />
        </AdminLayout>
    );
}

type HeadingProps = {
    column: { key: string; label: string; sortable: boolean };
    list: ListState;
    onSort: (column: string) => void;
};

/** A heading that sorts the list on its column. */
function Heading({ column, list, onSort }: HeadingProps) {
    const sorted = list.sort === column.key;
    const arrow = sorted ? (list.dir === 'asc' ? '▲' : '▼') : '↕';
    return (
        <th
            scope="col"
            aria-sort={sorted ? (list.dir === 'asc' ? 'ascending' : 'descending') : undefined}
            className="px-3 py-2 font-semibold"
        >
            <button
                type="button"
                onClick={() => onSort(column.key)}
                className="inline-flex min-h-6 items-center gap-1 hover:text-brand-600"
                data-testid={testId(`sort-${column.key.replace('_', '-')}`)}
            >
                {column.label}
                {column.key === 'created_at' ? ' (UTC)' : null} <span aria-hidden="true">{arrow}</span>
            </button>
        </th>
    );
}

/** How the write ended. */
function Result({ result }: { result: string | null }) {
    const t = useT();
    const label = resultLabel(result);
    return label ? (
        <span
            className={`rounded px-2 py-0.5 text-xs font-medium whitespace-nowrap ${resultColors(result)}`}
            data-testid={testId('result')}
        >
            {t(label)}
        </span>
    ) : null;
}

/** Browser and submitted fields of a row. */
function Detail({ row, administrator }: { row: LogRow; administrator: boolean }) {
    const t = useT();
    return (
        <dl className="space-y-2 text-xs">
            <div>
                <dt className="font-semibold">{t('admin.log.user_agent')}</dt>
                <dd className="break-all">{row.userAgent || '—'}</dd>
            </div>
            {row.reason ? (
                <div>
                    <dt className="font-semibold">{t('admin.log.reason')}</dt>
                    <dd data-testid={testId('reason')}>{row.reason}</dd>
                </div>
            ) : null}
            {administrator ? (
                <div>
                    <dt className="font-semibold">{t('admin.log.input')}</dt>
                    <dd>
                        {hasFields(row.data) ? (
                            <pre className="mt-1 max-h-96 overflow-auto break-all whitespace-pre-wrap">
                                {JSON.stringify(row.data, null, 2)}
                            </pre>
                        ) : (
                            '—'
                        )}
                    </dd>
                </div>
            ) : null}
        </dl>
    );
}
