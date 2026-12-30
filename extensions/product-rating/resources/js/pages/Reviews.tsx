/**
 * Product reviews (`product-rating::Reviews`): the reviews of the administrator's store, filtered by status, beside a
 * panel to approve, reject with a listed reason or answer the open one. Deleting for good is offered to system
 * administrators only (the server refuses anyone else).
 *
 * @aidlc-unit plugin-manager
 * @aidlc-story US-product-rating-moderate-review
 * @aidlc-story US-product-rating-moderation-accountability
 * @aidlc-story US-product-rating-shop-reply
 * @aidlc-story US-product-rating-delete-admin-only
 * @aidlc-adr ADR-plugin-manager-bundled-product-rating
 * @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces
 */

import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { DataTable, Pagination, SearchBox, type RowKey, type TableColumn } from '@gp247-core/components/DataTable';
import { FormField, Select, Textarea } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { listQuery, useListState, type ListState, type Paginated } from '@gp247-core/lib/list';

/** A review of the list. */
type Review = {
    id: number;
    storeId: string;
    productId: string;
    productName: string;
    customerName: string;
    rating: number;
    content: string;
    status: number;
    rejectReason: string;
    rejectNote: string;
    reply: string;
    verified: boolean;
    createdAt: string;
};

type Choice = { value: string; label: string };

type ReviewsProps = {
    rows: Paginated<Review>;
    list: ListState;
    status: string;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    reasons: Choice[];
    limits: { reply: number; note: number };
};

const testId = (element: string) => `product-rating-reviews-${element}`;
const URL = '/gp247_admin/product-rating/review';
const STATUS_KEYS: Record<number, string> = {
    0: 'admin.product_rating.pending',
    1: 'admin.product_rating.approved_state',
    2: 'admin.product_rating.rejected_state',
};

/** Product reviews page. */
export default function ReviewsPage(props: ReviewsProps) {
    const { rows, list, status, columns, searchHint, noResult } = props;
    const t = useT();
    const url = typeof window === 'undefined' ? URL : window.location.pathname;
    const nav = useListState(url, list);
    const canDelete = useCan('POST', `${url}/delete`);
    const [openId, setOpenId] = useState<number | null>(null);
    const open = rows.data.find((row) => row.id === openId) ?? null;
    const rowIds = rows.data.map((row) => row.id).join(',');
    const [selection, setSelection] = useState<{ rows: string; ids: RowKey[] }>({ rows: rowIds, ids: [] });
    const selected = selection.rows === rowIds ? selection.ids : [];
    const [confirming, setConfirming] = useState(false);
    const [deleting, setDeleting] = useState(false);

    const filter = (next: string) =>
        router.get(url, { ...listQuery({ ...list, page: 1 }), status: next }, { preserveScroll: true, replace: true });

    const tableColumns: TableColumn<Review>[] = columns.map((column) => ({
        ...column,
        render: (row) => {
            switch (column.key) {
                case 'rating':
                    return `${'★'.repeat(row.rating)} (${row.rating})`;
                case 'status':
                    return t(STATUS_KEYS[row.status] ?? STATUS_KEYS[0]);
                case 'content':
                    return row.content.length > 80 ? `${row.content.slice(0, 80)}…` : row.content;
                default:
                    return String(row[column.key as keyof Review] ?? '');
            }
        },
    }));

    const deleteSelected = () =>
        router.post(
            `${url}/delete`,
            { ids: selected },
            {
                preserveScroll: true,
                onStart: () => setDeleting(true),
                onSuccess: () => setSelection({ rows: rowIds, ids: [] }),
                onFinish: () => {
                    setDeleting(false);
                    setConfirming(false);
                },
            },
        );

    return (
        <AdminLayout titleKey="admin.product_rating.title">
            <div className="grid grid-cols-1 gap-6 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
                <Card
                    title={t('admin.product_rating.title')}
                    testId={testId('list')}
                    actions={
                        canDelete && selected.length > 0 ? (
                            <Button variant="danger" onClick={() => setConfirming(true)} testId={testId('delete')}>
                                {t('admin.product_rating.delete')} ({selected.length})
                            </Button>
                        ) : null
                    }
                >
                    <div className="mb-3 flex flex-wrap gap-2" role="group" data-testid={testId('status-filter')}>
                        {[
                            ['', 'admin.product_rating.all'],
                            ['pending', 'admin.product_rating.pending'],
                            ['approved', 'admin.product_rating.approved_state'],
                            ['rejected', 'admin.product_rating.rejected_state'],
                        ].map(([value, label]) => (
                            <Button
                                key={value}
                                variant={status === value ? 'primary' : 'secondary'}
                                onClick={() => filter(value)}
                                testId={testId(`status-${value || 'all'}`)}
                            >
                                {t(label)}
                            </Button>
                        ))}
                    </div>
                    <SearchBox
                        value={list.q}
                        placeholder={t('admin.product_rating.customer')}
                        hint={searchHint}
                        searchLabel={t('action.search')}
                        clearLabel={t('admin.search.clear')}
                        onSearch={nav.search}
                        testId={testId('search')}
                    />
                    {rows.data.length === 0 ? (
                        <EmptyState message={noResult} testId={testId('empty')} />
                    ) : (
                        <DataTable
                            columns={tableColumns}
                            rows={rows.data}
                            rowKey={(row) => row.id}
                            sort={list.sort}
                            dir={list.dir}
                            onSort={nav.sort}
                            selected={selected}
                            onSelect={(ids) => setSelection({ rows: rowIds, ids })}
                            activeKey={openId}
                            onOpen={(row) => setOpenId(row.id)}
                            selectLabel={t('action.select_item')}
                            testId={testId('table')}
                        />
                    )}
                    <Pagination
                        page={rows}
                        perPageLabel={t('admin.per_page')}
                        onPage={(next) => nav.page(next, rows.last_page)}
                        testId={testId('pager')}
                    />
                </Card>
                <div className="space-y-6">
                    {open ? <ModerationPanel key={open.id} review={open} props={props} /> : null}
                </div>
            </div>
            <ConfirmDialog
                open={confirming}
                message={t('admin.product_rating.delete_confirm')}
                confirmLabel={t('admin.product_rating.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={deleting}
                onConfirm={() => !deleting && deleteSelected()}
                onCancel={() => setConfirming(false)}
                testId={testId('delete-dialog')}
            />
        </AdminLayout>
    );
}

type PanelProps = { review: Review; props: ReviewsProps };

/** Panel of the open review: its text, then approve, reject with a reason, and the public reply. */
function ModerationPanel({ review, props }: PanelProps) {
    const t = useT();
    const { reasons, limits } = props;
    const approve = useForm({ id: review.id });
    const reject = useForm({ id: review.id, reason: review.rejectReason, text: review.rejectNote });
    const reply = useForm({ id: review.id, text: review.reply });

    const send = (form: typeof approve | typeof reject | typeof reply, path: string) => (event: FormEvent) => {
        event.preventDefault();
        form.post(`${URL}/${path}`, { preserveScroll: true });
    };

    return (
        <Card title={review.productName} testId={testId('panel')}>
            <p className="text-sm text-gray-600 dark:text-gray-300" data-testid={testId('panel-meta')}>
                {review.customerName} · {'★'.repeat(review.rating)} · {review.createdAt}
                {review.verified ? ` · ${t('admin.product_rating.verified')}` : ''}
            </p>
            <p className="mt-3 whitespace-pre-line" data-testid={testId('panel-content')}>
                {review.content}
            </p>
            <p className="mt-2 text-sm" data-testid={testId('panel-status')}>
                {t(STATUS_KEYS[review.status] ?? STATUS_KEYS[0])}
            </p>

            {review.status !== 1 ? (
                <form className="mt-4" onSubmit={send(approve, 'approve')}>
                    <Button type="submit" disabled={approve.processing} testId={testId('approve')}>
                        {t('admin.product_rating.approve')}
                    </Button>
                </form>
            ) : null}

            <form className="mt-4 space-y-3" onSubmit={send(reject, 'reject')}>
                <FormField
                    id="reject-reason"
                    label={t('admin.product_rating.reason')}
                    error={reject.errors.reason}
                    testId={testId('reject-reason-field')}
                >
                    <Select
                        id="reject-reason"
                        value={reject.data.reason}
                        options={[{ value: '', label: '—' }, ...reasons]}
                        invalid={Boolean(reject.errors.reason)}
                        testId={testId('reject-reason')}
                        onChange={(value) => reject.setData('reason', value)}
                    />
                </FormField>
                <FormField
                    id="reject-note"
                    label={t('admin.product_rating.note')}
                    error={reject.errors.text}
                    testId={testId('reject-note-field')}
                >
                    <Textarea
                        id="reject-note"
                        value={reject.data.text}
                        maxLength={limits.note}
                        invalid={Boolean(reject.errors.text)}
                        testId={testId('reject-note')}
                        onChange={(value) => reject.setData('text', value)}
                    />
                </FormField>
                <Button type="submit" variant="secondary" disabled={reject.processing} testId={testId('reject')}>
                    {t('admin.product_rating.reject')}
                </Button>
            </form>

            <form className="mt-4 space-y-3" onSubmit={send(reply, 'reply')}>
                <FormField
                    id="reply-text"
                    label={t('admin.product_rating.reply')}
                    error={reply.errors.text}
                    testId={testId('reply-field')}
                >
                    <Textarea
                        id="reply-text"
                        value={reply.data.text}
                        maxLength={limits.reply}
                        invalid={Boolean(reply.errors.text)}
                        testId={testId('reply-text')}
                        onChange={(value) => reply.setData('text', value)}
                    />
                </FormField>
                <Button type="submit" disabled={reply.processing} testId={testId('reply')}>
                    {t('admin.product_rating.reply')}
                </Button>
            </form>
        </Card>
    );
}
