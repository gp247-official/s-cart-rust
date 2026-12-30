/**
 * Custom fields (`core::custom_field/Index`): the definitions of the extra fields entity forms show, as a list beside
 * a panel to add one or edit the open one. Choice kinds edit their choices as value / label rows.
 *
 * @aidlc-unit admin-shell
 * @aidlc-story US-CMP-custom-field-hardening
 * @aidlc-adr ADR-shop-admin-custom-field-seam
 * @aidlc-adr ADR-admin-shell-list-form-protocol
 */

import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card, EmptyState } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { DataTable, Pagination, SearchBox, type RowKey, type TableColumn } from '../../components/DataTable';
import { FormField, Input, Select, Toggle } from '../../components/fields';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { choiceRows, serializeChoices, type ChoiceRow } from '../../lib/customField';
import { useT } from '../../lib/i18n';
import { postedListState, useListState, type ListState, type Paginated } from '../../lib/list';

/** A stored definition. */
type Definition = {
    id: string;
    type: string;
    code: string;
    name: string;
    required: number;
    status: number;
    option: string | null;
    default: string | null;
};

type Choice = { value: string; label: string };
type Limits = { code: number; name: number; default: number };

type IndexProps = {
    rows: Paginated<Definition>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    editing: Definition | null;
    editMissing: boolean;
    entities: Choice[];
    options: Choice[];
    choiceKinds: string[];
    limits: Limits;
};

const testId = (element: string) => `admin-shell-custom-field-${element}`;
const URL = '/gp247_admin/custom_field';

/** Custom field definitions page. */
export default function CustomFieldIndex(props: IndexProps) {
    const { rows, list, columns, searchHint, noResult, editing, editMissing, entities } = props;
    const t = useT();
    const url = typeof window === 'undefined' ? URL : window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    const canWrite = useCan('POST', url);
    const rowIds = rows.data.map((row) => row.id).join(',');
    const [selection, setSelection] = useState<{ rows: string; ids: RowKey[] }>({ rows: rowIds, ids: [] });
    const selected = selection.rows === rowIds ? selection.ids : [];
    const [confirming, setConfirming] = useState(false);
    const [deleting, setDeleting] = useState(false);
    const entityLabel = (table: string) => entities.find((entity) => entity.value === table)?.label ?? table;
    // WHY: the list is sorted by creation time (newest first) without showing that column.
    const tableColumns: TableColumn<Definition>[] = columns
        .filter((column) => column.key !== 'created_at')
        .map((column) => ({
            ...column,
            render: (row) =>
                column.key === 'type' ? entityLabel(row.type) : String(row[column.key as keyof Definition] ?? ''),
        }));
    tableColumns.push({
        key: 'state',
        label: t('admin.custom_field.status'),
        sortable: false,
        render: (row) =>
            `${t(row.status === 1 ? 'admin.on' : 'admin.off')}${row.required === 1 ? ` · ${t('admin.custom_field.required')}` : ''}`,
    });

    const deleteSelected = () =>
        router.post(
            `${url}/delete`,
            { ids: selected, list: postedListState(list) },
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
        <AdminLayout titleKey="admin.menu_titles.custom_field">
            <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
                <Card
                    title={t('admin.custom_field.list')}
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
                        placeholder={t('admin.custom_field.search_place')}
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
                    {canWrite ? (
                        <DefinitionPanel
                            key={editing ? JSON.stringify(editing) : 'new'}
                            record={editing}
                            url={url}
                            props={props}
                            onClose={() => nav.open(null)}
                        />
                    ) : null}
                </div>
            </div>
            <ConfirmDialog
                open={confirming}
                message={t('admin.custom_field.confirm_delete')}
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

type PanelProps = { record: Definition | null; url: string; props: IndexProps; onClose: () => void };

/** Panel adding a definition, or editing the open one. */
function DefinitionPanel({ record, url, props, onClose }: PanelProps) {
    const t = useT();
    const { entities, options, choiceKinds, limits, list } = props;
    const prefix = record ? 'edit' : 'add';
    const form = useForm({
        type: record?.type ?? '',
        code: record?.code ?? '',
        name: record?.name ?? '',
        option: record?.option || 'text',
        required: record?.required === 1 ? '1' : '0',
        status: record ? (record.status === 1 ? '1' : '0') : '1',
    });
    const [choices, setChoices] = useState<ChoiceRow[]>(() => choiceRows(record?.default));
    const hasChoices = choiceKinds.includes(form.data.option);
    // WHY: the choice list is posted as `default` by `transform`, so its error is not a key of the form state.
    const choiceError = (form.errors as Partial<Record<string, string>>).default;
    const setChoice = (index: number, patch: Partial<ChoiceRow>) =>
        setChoices((rows) => rows.map((row, at) => (at === index ? { ...row, ...patch } : row)));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            default: hasChoices ? serializeChoices(choices) : '',
            list: postedListState(list),
        }));
        form.post(record ? `${url}/${record.id}` : url, { preserveScroll: true });
    };
    const id = (name: string) => `custom-field-${prefix}-${name}`;
    return (
        <Card
            title={record ? t('admin.custom_field.form_edit') : t('admin.custom_field.form_new')}
            testId={testId(prefix)}
            actions={
                record ? (
                    <Button variant="ghost" onClick={onClose} testId={testId('edit-close')}>
                        {t('action.confirm_cancel')}
                    </Button>
                ) : null
            }
        >
            <form onSubmit={submit} noValidate className="space-y-4" data-testid={testId(`${prefix}-form`)}>
                <FormField
                    id={id('type')}
                    label={t('admin.custom_field.type')}
                    error={form.errors.type}
                    testId={testId(`${prefix}-type`)}
                >
                    <Select
                        id={id('type')}
                        value={form.data.type}
                        options={[{ value: '', label: t('admin.custom_field.select_entity') }, ...entities]}
                        invalid={Boolean(form.errors.type)}
                        onChange={(value) => form.setData('type', value)}
                        testId={testId(`${prefix}-type`)}
                    />
                </FormField>
                <FormField
                    id={id('code')}
                    label={t('admin.custom_field.code')}
                    hint={t('admin.custom_field.code_help')}
                    error={form.errors.code}
                    testId={testId(`${prefix}-code`)}
                >
                    <Input
                        id={id('code')}
                        value={form.data.code}
                        maxLength={limits.code}
                        invalid={Boolean(form.errors.code)}
                        onChange={(value) => form.setData('code', value)}
                        testId={testId(`${prefix}-code`)}
                    />
                </FormField>
                <FormField
                    id={id('name')}
                    label={t('admin.custom_field.name')}
                    error={form.errors.name}
                    testId={testId(`${prefix}-name`)}
                >
                    <Input
                        id={id('name')}
                        value={form.data.name}
                        maxLength={limits.name}
                        invalid={Boolean(form.errors.name)}
                        onChange={(value) => form.setData('name', value)}
                        testId={testId(`${prefix}-name`)}
                    />
                </FormField>
                <FormField
                    id={id('option')}
                    label={t('admin.custom_field.option')}
                    error={form.errors.option}
                    testId={testId(`${prefix}-option`)}
                >
                    <Select
                        id={id('option')}
                        value={form.data.option}
                        options={options}
                        invalid={Boolean(form.errors.option)}
                        onChange={(value) => form.setData('option', value)}
                        testId={testId(`${prefix}-option`)}
                    />
                </FormField>
                {hasChoices ? (
                    <div className="space-y-2" data-testid={testId(`${prefix}-choices`)}>
                        <p className="text-sm font-medium">{t('admin.custom_field.options')}</p>
                        {choices.map((row, index) => (
                            <div key={index} className="flex gap-2">
                                <Input
                                    id={id(`choice-value-${index}`)}
                                    value={row.value}
                                    placeholder={t('admin.custom_field.option_key')}
                                    aria-label={t('admin.custom_field.option_key')}
                                    onChange={(value) => setChoice(index, { value })}
                                    testId={testId(`${prefix}-choice-value-${index}`)}
                                />
                                <Input
                                    id={id(`choice-label-${index}`)}
                                    value={row.label}
                                    placeholder={t('admin.custom_field.option_label')}
                                    aria-label={t('admin.custom_field.option_label')}
                                    onChange={(label) => setChoice(index, { label })}
                                    testId={testId(`${prefix}-choice-label-${index}`)}
                                />
                                <Button
                                    variant="ghost"
                                    onClick={() => setChoices((rows) => rows.filter((_, at) => at !== index))}
                                    testId={testId(`${prefix}-choice-remove-${index}`)}
                                >
                                    {t('admin.custom_field.option_remove_row')}
                                </Button>
                            </div>
                        ))}
                        <Button
                            variant="ghost"
                            onClick={() => setChoices((rows) => [...rows, { value: '', label: '' }])}
                            testId={testId(`${prefix}-choice-add`)}
                        >
                            {t('admin.custom_field.option_add_row')}
                        </Button>
                        <p className="text-xs text-gray-500 dark:text-gray-400">
                            {t('admin.custom_field.option_editor_help')}
                        </p>
                        {choiceError ? (
                            <p
                                role="alert"
                                className="text-sm text-red-600 dark:text-red-400"
                                data-testid={testId(`${prefix}-choices-error`)}
                            >
                                {choiceError}
                            </p>
                        ) : null}
                    </div>
                ) : null}
                <div className="flex flex-wrap gap-6">
                    <label className="flex items-center gap-2 text-sm">
                        <Toggle
                            id={id('required')}
                            checked={form.data.required === '1'}
                            label={t('admin.custom_field.required')}
                            onChange={(on) => form.setData('required', on ? '1' : '0')}
                            testId={testId(`${prefix}-required`)}
                        />
                        {t('admin.custom_field.required')}
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <Toggle
                            id={id('status')}
                            checked={form.data.status === '1'}
                            label={t('admin.custom_field.status')}
                            onChange={(on) => form.setData('status', on ? '1' : '0')}
                            testId={testId(`${prefix}-status`)}
                        />
                        {t('admin.custom_field.status')}
                    </label>
                </div>
                <div className="flex justify-end">
                    <Button type="submit" busy={form.processing} testId={testId(`${prefix}-submit`)}>
                        {record ? t('action.save') : t('action.add')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
