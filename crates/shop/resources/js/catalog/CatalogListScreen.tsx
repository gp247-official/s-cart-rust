/**
 * Layout of the list / panel catalog screens (ADR-admin-shell-list-form-protocol): the list on the left, and on the
 * right the panel editing the open record, or adding one when the administrator may write. Each screen supplies its
 * columns and its form.
 *
 * AI-DLC: unit shop-admin · story US-SADM-002
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-002
 * @aidlc-story US-SADM-product-tag-manager
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { useForm } from '@inertiajs/react';
import { useState, type FormEvent, type ReactNode } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { type TableColumn } from '@gp247-core/components/DataTable';
import { FormField, Input, Toggle } from '@gp247-core/components/fields';
import { ListPanel } from '@gp247-core/components/ListPanel';
import { StorePicker } from '@gp247-core/components/StorePicker';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { postedListState, useListState, type ListState } from '@gp247-core/lib/list';
import { SeoPanel } from '@gp247-front/components/SeoPanel';
import { SeoTabs } from '@gp247-front/components/SeoTabs';
import { seoFormValue, type SeoPanelState } from '@gp247-front/components/seoPreview';
import { type ListScreenProps } from './listing';

/** What a screen tells the layout. */
type CatalogListScreenProps<T extends { id: string | number }> = ListScreenProps<T> & {
    /** Translation key of the title. */
    titleKey: string;
    /** `data-testid` prefix, `shop-admin-<screen>`. */
    testPrefix: string;
    /** Cell of `row` in column `key`. */
    cell: (row: T, key: string) => ReactNode;
    /** Panel of `record` (`null` = add), posting to `url`. */
    panel: (args: PanelArgs<T>) => ReactNode;
    /** The panel is offered even when the administrator may not write (false hides it). */
    canWrite?: boolean;
    /** Note shown above the panel. */
    notice?: string | null;
};

/** What the layout gives a panel. */
export type PanelArgs<T> = {
    record: T | null;
    url: string;
    canWrite: boolean;
    list: ListState;
    onClose?: () => void;
    testId: (element: string) => string;
};

/** List beside the add / edit panel. */
export function CatalogListScreen<T extends { id: string | number }>(props: CatalogListScreenProps<T>) {
    const {
        rows,
        list,
        columns,
        searchHint,
        noResult,
        editing,
        editMissing,
        titleKey,
        testPrefix,
        cell,
        panel,
        notice,
    } = props;
    const t = useT();
    const url = window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    const allowed = useCan('POST', url);
    const canWrite = allowed && props.canWrite !== false;
    const testId = (element: string) => `${testPrefix}-${element}`;
    const tableColumns: TableColumn<T>[] = columns.map((column) => ({
        ...column,
        render: (row) => cell(row, column.key),
    }));

    return (
        <AdminLayout titleKey={titleKey}>
            <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
                <ListPanel
                    title={t(titleKey)}
                    url={url}
                    rows={rows}
                    list={list}
                    columns={tableColumns}
                    rowKey={(row) => row.id}
                    searchHint={searchHint}
                    noResult={noResult}
                    editingId={editing?.id ?? null}
                    nav={nav}
                    testId={testId}
                />
                <div className="space-y-6">
                    {notice ? (
                        <p className="text-sm text-gray-600 dark:text-gray-300" data-testid={testId('notice')}>
                            {notice}
                        </p>
                    ) : null}
                    {editMissing ? (
                        <p
                            role="alert"
                            className="text-sm text-amber-700 dark:text-amber-300"
                            data-testid={testId('missing')}
                        >
                            {t('admin.list.record_missing')}
                        </p>
                    ) : null}
                    {editing
                        ? panel({
                              record: editing,
                              url: `${url}/${editing.id}`,
                              canWrite,
                              list,
                              onClose: () => nav.open(null),
                              testId,
                          })
                        : canWrite
                          ? panel({ record: null, url, canWrite, list, testId })
                          : null}
                </div>
            </div>
        </AdminLayout>
    );
}

/** A text field of a catalog form. */
export type TextFieldSpec = {
    name: string;
    label: string;
    max?: number;
    hint?: string;
    numeric?: boolean;
    /** Shown, but not to be changed for this record. */
    disabled?: boolean;
};

type CatalogFormProps = {
    /** Field values as posted; texts and `"1"` / `"0"` switches. */
    initial: Record<string, string>;
    /** Text fields, in order. */
    fields: TextFieldSpec[];
    /** Switch fields: name → label. */
    switches?: { name: string; label: string; disabled?: boolean }[];
    /** What the administrator should know before editing, above the fields. */
    notice?: ReactNode;
    /** Extra controls rendered after the text fields. */
    extra?: (form: CatalogFormState) => ReactNode;
    /** SEO panel of a content with a public address: its state, the languages, and which field names it. */
    seo?: { state: SeoPanelState | null; languages: { code: string; name: string }[]; nameField: string };
    /** Stores offered for a new record (root administrator of a multi-store site). */
    stores?: { value: string; label: string }[] | null;
    args: PanelArgs<unknown>;
    titleAdd: string;
    titleEdit: string;
};

/** The form state handed to extra controls. */
export type CatalogFormState = {
    data: Record<string, string>;
    errors: Partial<Record<string, string>>;
    setData: (name: string, value: string) => void;
};

/** Add or edit panel built from field specs. */
export function CatalogForm({
    initial,
    fields,
    switches = [],
    notice,
    extra,
    seo,
    stores,
    args,
    titleAdd,
    titleEdit,
}: CatalogFormProps) {
    const t = useT();
    const { record, url, canWrite, list, onClose, testId } = args;
    const prefix = record ? 'edit' : 'add';
    const form = useForm<Record<string, string>>({ ...initial, store_id: '' });
    const errors = form.errors as Partial<Record<string, string>>;
    const setData = (name: string, value: string) => form.setData(name, value);
    // WHY: the form's own values are flat texts; the SEO panel is an object, kept beside them and posted as `seo`.
    const [seoValue, setSeoValue] = useState(() =>
        seoFormValue(seo?.state, seo?.languages.map((language) => language.code) ?? []),
    );
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, ...(seo ? { seo: seoValue } : {}), list: postedListState(list) }));
        form.post(url, { preserveScroll: true, onSuccess: () => (record ? undefined : form.reset()) });
    };
    const general = (
        <>
            {fields.map((field) => (
                <FormField
                    key={field.name}
                    id={`${testId(prefix)}-${field.name}`}
                    label={field.label}
                    hint={field.hint}
                    error={errors[field.name]}
                    testId={testId(`${prefix}-${field.name}`)}
                >
                    <Input
                        id={`${testId(prefix)}-${field.name}`}
                        value={form.data[field.name] ?? ''}
                        maxLength={field.max}
                        inputMode={field.numeric ? 'numeric' : undefined}
                        disabled={!canWrite || field.disabled}
                        invalid={Boolean(errors[field.name])}
                        onChange={(value) => setData(field.name, value)}
                        testId={testId(`${prefix}-${field.name}`)}
                    />
                </FormField>
            ))}
            {extra ? extra({ data: form.data, errors, setData }) : null}
            {switches.map((item) => (
                <div key={item.name} className="flex items-center gap-3">
                    <Toggle
                        id={`${testId(prefix)}-${item.name}`}
                        checked={form.data[item.name] === '1'}
                        label={item.label}
                        disabled={!canWrite || item.disabled}
                        onChange={(on) => setData(item.name, on ? '1' : '0')}
                        testId={testId(`${prefix}-${item.name}`)}
                    />
                    <span className="text-sm">{item.label}</span>
                </div>
            ))}
        </>
    );
    return (
        <Card
            title={record ? titleEdit : titleAdd}
            testId={testId(prefix)}
            actions={
                onClose ? (
                    <Button variant="ghost" onClick={onClose} testId={testId('edit-close')}>
                        {t('action.confirm_cancel')}
                    </Button>
                ) : null
            }
        >
            <form onSubmit={submit} noValidate className="space-y-4">
                {notice}
                {!record && stores ? (
                    <StorePicker
                        label={t('admin.catalog.choose_store')}
                        stores={stores}
                        value={form.data.store_id}
                        error={errors.store_id}
                        onChange={(value) => setData('store_id', value)}
                        testId={testId('add-store')}
                    />
                ) : null}
                {seo ? (
                    <SeoTabs
                        errors={errors}
                        testId={testId(prefix)}
                        seo={
                            <SeoPanel
                                value={seoValue}
                                onChange={setSeoValue}
                                languages={seo.languages}
                                urls={seo.state?.urls}
                                errors={errors}
                                own={() => ({ title: form.data[seo.nameField] ?? '', description: '' })}
                                disabled={!canWrite}
                            />
                        }
                    >
                        {general}
                    </SeoTabs>
                ) : (
                    general
                )}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId(`${prefix}-submit`)}>
                            {record ? t('action.save') : t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}
