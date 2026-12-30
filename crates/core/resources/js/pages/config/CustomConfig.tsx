/**
 * Custom configuration (`core::config/CustomConfig`): free key / value rows of the current store, as a searchable,
 * sortable list beside an edit panel. The list state lives in the query string, so a save comes back to the same
 * keyword, order, page and open row.
 *
 * AI-DLC: unit admin-shell · story US-UI-005
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-005
 * @aidlc-story US-UI-002
 * @aidlc-story US-LW-002
 * @aidlc-story US-AUI-two-panel-state-preservation
 * @aidlc-story US-admin-shell-list-search-trim
 * @aidlc-story US-admin-shell-list-search-scope-hint
 * @aidlc-story US-admin-shell-store-scoped-resource
 * @aidlc-adr ADR-admin-shell-list-form-protocol
 */

import { router, useForm } from '@inertiajs/react';
import { useEffect, useState, type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { DataTable, Pagination, SearchBox, type RowKey, type TableColumn } from '../../components/DataTable';
import { FormField, Input, Textarea } from '../../components/fields';
import { Tabs, type TabLink } from '../../components/Tabs';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { postedListState, useListState, type ListState, type Paginated } from '../../lib/list';

/** A custom configuration row. */
export type CustomConfigRow = { id: number; key: string; value: string | null; detail: string | null };

type CustomConfigProps = {
    tabs: TabLink[];
    active: string;
    title: string;
    rows: Paginated<CustomConfigRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    editing: CustomConfigRow | null;
    editMissing: boolean;
    limits: { key: number; detail: number };
};

const testId = (element: string) => `admin-shell-custom-config-${element}`;

/** Custom configuration page. */
export default function CustomConfigPage(props: CustomConfigProps) {
    const { tabs, active, title, rows, list, columns, searchHint, noResult, editing, editMissing, limits } = props;
    const t = useT();
    const url = tabs.find((tab) => tab.key === active)?.url ?? window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    const canWrite = useCan('POST', url);
    const canEdit = useCan('POST', editing ? `${url}/${editing.id}` : url);
    // WHY: a selection belongs to the rows it was made on; once the rows change (search, page, delete) it is
    // dropped, so a delete never targets rows the administrator can no longer see.
    const rowIds = rows.data.map((row) => row.id).join(',');
    const [selection, setSelection] = useState<{ rows: string; ids: RowKey[] }>({ rows: rowIds, ids: [] });
    const selected = selection.rows === rowIds ? selection.ids : [];
    const setSelected = (ids: RowKey[]) => setSelection({ rows: rowIds, ids });
    const [confirming, setConfirming] = useState(false);
    const [deleting, setDeleting] = useState(false);
    const tableColumns: TableColumn<CustomConfigRow>[] = columns.map((column) => ({
        ...column,
        render: (row) => row[column.key as 'key' | 'value' | 'detail'] ?? '',
    }));

    const deleteSelected = () =>
        router.post(
            `${url}/delete`,
            { ids: selected, edit: editing?.id ?? null, list: postedListState(list) },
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
        <AdminLayout titleKey="admin.cfg_title">
            <Tabs tabs={tabs} active={active} testId="admin-shell-config-tab" />
            <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
                <Card
                    title={title}
                    testId={testId('list')}
                    actions={
                        canWrite && selected.length > 0 ? (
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
                        <DataTable
                            columns={tableColumns}
                            rows={rows.data}
                            rowKey={(row) => row.id}
                            sort={list.sort}
                            dir={list.dir}
                            onSort={nav.sort}
                            selected={selected}
                            onSelect={setSelected}
                            activeKey={editing?.id ?? null}
                            onOpen={(row) => nav.open(row.id)}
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
                    {editMissing ? (
                        <p
                            role="alert"
                            className="text-sm text-amber-700 dark:text-amber-400"
                            data-testid={testId('missing')}
                        >
                            {t('admin.list.record_missing')}
                        </p>
                    ) : null}
                    {editing ? (
                        <EditPanel
                            key={editing.id}
                            row={editing}
                            url={url}
                            list={list}
                            limits={limits}
                            canWrite={canEdit}
                            onClose={() => nav.open(null)}
                        />
                    ) : canWrite ? (
                        <AddPanel url={url} list={list} limits={limits} />
                    ) : null}
                </div>
            </div>
            <ConfirmDialog
                open={confirming}
                message={t('action.delete_confirm')}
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

type PanelProps = { url: string; list: ListState; limits: { key: number; detail: number } };

/** Form adding a row; on success the server opens the new row in the edit panel. */
function AddPanel({ url, list, limits }: PanelProps) {
    const t = useT();
    const form = useForm({ key: '', value: '', detail: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, list: postedListState(list) }));
        form.post(url, { preserveScroll: true, onSuccess: () => form.reset() });
    };
    return (
        <Card title={t('admin.admin_custom_config.add_new')} testId={testId('add')}>
            <form onSubmit={submit} noValidate className="space-y-4">
                <FormField
                    id="custom-key"
                    label={t('admin.admin_custom_config.add_new_key')}
                    error={form.errors.key}
                    testId={testId('add-key')}
                >
                    <Input
                        id="custom-key"
                        value={form.data.key}
                        maxLength={limits.key}
                        invalid={Boolean(form.errors.key)}
                        onChange={(value) => form.setData('key', value)}
                        testId={testId('add-key')}
                    />
                </FormField>
                <ValueFields
                    prefix="add"
                    value={form.data.value}
                    detail={form.data.detail}
                    errors={form.errors}
                    limits={limits}
                    onValue={(value) => form.setData('value', value)}
                    onDetail={(value) => form.setData('detail', value)}
                />
                <div className="flex justify-end">
                    <Button type="submit" busy={form.processing} testId={testId('add-submit')}>
                        {t('action.add')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

/** Edit panel of the open row: the key is shown, value and detail can change. */
function EditPanel({
    row,
    url,
    list,
    limits,
    canWrite,
    onClose,
}: PanelProps & { row: CustomConfigRow; canWrite: boolean; onClose: () => void }) {
    const t = useT();
    const form = useForm({ value: row.value ?? '', detail: row.detail ?? '' });
    useEffect(() => {
        form.setDefaults({ value: row.value ?? '', detail: row.detail ?? '' });
        // WHY: only a new saved row resets the defaults; re-running on every render would drop the typed text.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [row.value, row.detail]);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, list: postedListState(list) }));
        form.post(`${url}/${row.id}`, { preserveScroll: true });
    };
    return (
        <Card
            title={row.key}
            testId={testId('edit')}
            actions={
                <Button variant="ghost" onClick={onClose} testId={testId('edit-close')}>
                    {t('action.confirm_cancel')}
                </Button>
            }
        >
            <form onSubmit={submit} noValidate className="space-y-4">
                <ValueFields
                    prefix="edit"
                    value={form.data.value}
                    detail={form.data.detail}
                    errors={form.errors}
                    limits={limits}
                    onValue={(value) => form.setData('value', value)}
                    onDetail={(value) => form.setData('detail', value)}
                />
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId('edit-submit')}>
                            {t('action.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}

type ValueFieldsProps = {
    prefix: 'add' | 'edit';
    value: string;
    detail: string;
    errors: Partial<Record<string, string>>;
    limits: { detail: number };
    onValue: (value: string) => void;
    onDetail: (value: string) => void;
};

/** Value and detail inputs shared by the add and edit panels. */
function ValueFields({ prefix, value, detail, errors, limits, onValue, onDetail }: ValueFieldsProps) {
    const t = useT();
    const valueId = `custom-${prefix}-value`;
    const detailId = `custom-${prefix}-detail`;
    return (
        <>
            <FormField
                id={valueId}
                label={t('admin.admin_custom_config.add_new_value')}
                error={errors.value}
                testId={testId(`${prefix}-value`)}
            >
                <Textarea
                    id={valueId}
                    value={value}
                    invalid={Boolean(errors.value)}
                    onChange={onValue}
                    testId={testId(`${prefix}-value`)}
                />
            </FormField>
            <FormField
                id={detailId}
                label={t('admin.admin_custom_config.add_new_detail')}
                error={errors.detail}
                testId={testId(`${prefix}-detail`)}
            >
                <Input
                    id={detailId}
                    value={detail}
                    maxLength={limits.detail}
                    invalid={Boolean(errors.detail)}
                    onChange={onDetail}
                    testId={testId(`${prefix}-detail`)}
                />
            </FormField>
        </>
    );
}
