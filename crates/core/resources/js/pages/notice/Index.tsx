/**
 * The notices of the signed-in administrator (`core::notice/Index`): search, filters, marking as read and deleting. A
 * notice leads to its record.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-realtime-notifications
 * @aidlc-adr ADR-admin-shell-realtime-notifications
 */

import { router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { Pagination, SearchBox } from '../../components/DataTable';
import { FormField, Select } from '../../components/fields';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';
import type { PagedRows } from '../../lib/list';
import { localTime, noticeQuery, refreshNotices, type NoticeFilters, type NoticeItem } from '../../lib/notices';
import type { AdminSharedProps } from '../../lib/types';

type NoticesProps = {
    rows: PagedRows<NoticeItem>;
    kinds: { key: string; label: string }[];
    filters: NoticeFilters;
    unread: number;
    keepDays: { read: number; all: number };
};

const testId = (element: string) => `admin-notice-${element}`;

/** The screen. */
export default function NoticesPage({ rows, kinds, filters, unread, keepDays }: NoticesProps) {
    const t = useT();
    const { locale } = usePage<AdminSharedProps>().props;
    const url = window.location.pathname;
    const visit = (next: NoticeFilters, page = 1) =>
        router.get(url, noticeQuery(next, page), { preserveScroll: true, preserveState: true, replace: true });
    // WHY keyed by the rows: a selection must never delete notices the administrator can no longer see.
    const shown = rows.data.map((row) => row.id).join(',');
    const [selection, setSelection] = useState<{ shown: string; ids: number[] }>({ shown, ids: [] });
    const selected = selection.shown === shown ? selection.ids : [];
    const select = (ids: number[]) => setSelection({ shown, ids });
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const send = (action: string, data: { ids?: number[]; all?: boolean }) =>
        router.post(`${url}/${action}`, data, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onSuccess: () => {
                select([]);
                refreshNotices();
            },
            onFinish: () => {
                setBusy(false);
                setConfirming(false);
            },
        });
    const any = { value: '', label: t('admin.notice.filter_any') };
    const { current_page: current, last_page: last } = rows;
    // WHY: deleting or marking everything on the last page leaves an empty one behind, while earlier pages have rows.
    useEffect(() => {
        if (last !== null && last >= 1 && current > last) {
            visit(filters, last);
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [current, last]);
    const allSelected = rows.data.length > 0 && selected.length === rows.data.length;

    return (
        <AdminLayout titleKey="admin.notice.bell">
            <Card
                title={t('admin.notice.title')}
                hint={t('admin.notice.keep_hint', { read: keepDays.read, days: keepDays.all })}
                testId={testId('list')}
                actions={
                    <div className="flex flex-wrap gap-2">
                        {selected.length > 0 ? (
                            <>
                                <Button
                                    variant="secondary"
                                    busy={busy}
                                    onClick={() => send('read', { ids: selected })}
                                    testId={testId('mark')}
                                >
                                    {t('admin.notice.mark_selected')} ({selected.length})
                                </Button>
                                <Button variant="danger" onClick={() => setConfirming(true)} testId={testId('delete')}>
                                    {t('action.delete')} ({selected.length})
                                </Button>
                            </>
                        ) : null}
                        {unread > 0 ? (
                            <Button
                                variant="secondary"
                                busy={busy}
                                onClick={() => send('read', { all: true })}
                                testId={testId('mark-all')}
                            >
                                {t('admin.notice.mark_all_read')}
                            </Button>
                        ) : null}
                    </div>
                }
            >
                <SearchBox
                    value={filters.q ?? ''}
                    placeholder={t('action.search')}
                    hint={t('admin.notice.search_hint')}
                    searchLabel={t('action.search')}
                    clearLabel={t('admin.search.clear')}
                    onSearch={(q) => visit({ ...filters, q })}
                    testId={testId('search')}
                />
                <div className="mt-4 grid gap-4 sm:grid-cols-2">
                    <FormField id={testId('kind')} label={t('admin.notice.type')} testId={testId('kind-field')}>
                        <Select
                            id={testId('kind')}
                            value={filters.kind ?? ''}
                            options={[any, ...kinds.map((kind) => ({ value: kind.key, label: kind.label }))]}
                            onChange={(kind) => visit({ ...filters, kind })}
                            testId={testId('kind')}
                        />
                    </FormField>
                    <FormField id={testId('state')} label={t('admin.notice.state')} testId={testId('state-field')}>
                        <Select
                            id={testId('state')}
                            value={filters.state ?? ''}
                            options={[
                                any,
                                { value: 'unread', label: t('admin.notice.filter_unread') },
                                { value: 'read', label: t('admin.notice.filter_read') },
                            ]}
                            onChange={(state) => visit({ ...filters, state })}
                            testId={testId('state')}
                        />
                    </FormField>
                </div>
                {rows.data.length === 0 ? (
                    <EmptyState message={t('admin.notice.empty')} testId={testId('empty')} />
                ) : (
                    <div className="mt-4 overflow-x-auto">
                        <table className="stack-table" data-testid={testId('table')}>
                            <thead>
                                <tr>
                                    <th scope="col" className="w-8">
                                        <input
                                            type="checkbox"
                                            aria-label={t('admin.notice.select_all')}
                                            checked={allSelected}
                                            onChange={() => select(allSelected ? [] : rows.data.map((row) => row.id))}
                                            data-testid={testId('select-all')}
                                        />
                                    </th>
                                    {['content', 'type', 'state', 'created_at'].map((heading) => (
                                        <th key={heading} scope="col" className="font-semibold">
                                            {t(`admin.notice.${heading}`)}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody>
                                {rows.data.map((row) => (
                                    <tr key={row.id} data-testid={testId('row')}>
                                        <td>
                                            <input
                                                type="checkbox"
                                                aria-label={`${t('action.select_item')}: ${row.text}`}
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
                                        <td className="min-w-56 break-words">
                                            <button
                                                type="button"
                                                onClick={() =>
                                                    router.post(
                                                        `${url}/${row.id}/open`,
                                                        {},
                                                        { onFinish: refreshNotices },
                                                    )
                                                }
                                                className={`text-left hover:text-brand-600 hover:underline ${row.read ? '' : 'font-semibold'}`}
                                                data-testid={testId('open')}
                                            >
                                                {row.text}
                                            </button>
                                        </td>
                                        <td data-label={t('admin.notice.type')}>{row.kind}</td>
                                        <td data-label={t('admin.notice.state')} data-testid={testId('row-state')}>
                                            {t(row.read ? 'admin.notice.filter_read' : 'admin.notice.filter_unread')}
                                        </td>
                                        <td data-label={t('admin.notice.created_at')}>
                                            {localTime(row.createdAt, locale)}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <Pagination
                    page={rows}
                    perPageLabel={t('admin.per_page')}
                    onPage={(page) => visit(filters, page)}
                    testId={testId('pager')}
                />
            </Card>
            <ConfirmDialog
                open={confirming}
                message={t('admin.notice.delete_confirm', { count: selected.length })}
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() => !busy && send('delete', { ids: selected })}
                onCancel={() => setConfirming(false)}
                testId={testId('delete-dialog')}
            />
        </AdminLayout>
    );
}
