/**
 * Layout of the list / panel screens of the front CMS (ADR-admin-shell-list-form-protocol): the list on the left,
 * and on the right the panel editing the open record, or adding one when the administrator may write. Each screen
 * supplies its columns and its form; the server checks every field, the store and the permission.
 *
 * AI-DLC: unit front-admin · story US-FADM-006
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-006
 * @aidlc-story US-FADM-store-content-assignment
 */

import { type FormDataType } from '@inertiajs/core';
import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { type TableColumn } from '@gp247-core/components/DataTable';
import { ListPanel } from '@gp247-core/components/ListPanel';
import { StorePicker } from '@gp247-core/components/StorePicker';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { postedListState, useListState, type ListState } from '@gp247-core/lib/list';
import { type ListScreenProps } from './listing';

/** What the layout gives a panel. Screens key the panel by the record's JSON, so a save remounts it with the
 * values the server normalized (slugged code, trimmed text, `/`-prefixed path). */
export type PanelArgs<T> = {
    record: T | null;
    url: string;
    canWrite: boolean;
    list: ListState;
    onClose?: () => void;
    testId: (element: string) => string;
};

type ContentScreenProps<T extends { id: string }, D extends { id: string }> = ListScreenProps<T, D> & {
    /** Translation key of the title. */
    titleKey: string;
    /** `data-testid` prefix, `front-admin-<screen>`. */
    testPrefix: string;
    /** Cell of `row` in column `key`. */
    cell: (row: T, key: string) => ReactNode;
    /** Panel of `record` (`null` = add). */
    panel: (args: PanelArgs<D>) => ReactNode;
    /** Buttons beside the list title (links to related screens). */
    actions?: ReactNode;
    /** Buttons at the end of a row. */
    rowActions?: (row: T) => ReactNode;
};

/** List beside the add / edit panel. */
export function ContentScreen<T extends { id: string }, D extends { id: string }>(props: ContentScreenProps<T, D>) {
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
        actions,
        rowActions,
    } = props;
    const t = useT();
    const url = window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    const canCreate = useCan('POST', url);
    // WHY: saving an open record posts to `<url>/<id>`, which a permission may allow apart from creating.
    const canEdit = useCan('POST', editing ? `${url}/${editing.id}` : url);
    const testId = (element: string) => `${testPrefix}-${element}`;
    const tableColumns: TableColumn<T>[] = [
        ...columns.map((column) => ({ ...column, render: (row: T) => cell(row, column.key) })),
        ...(rowActions ? [{ key: 'actions', label: '', end: true, render: rowActions }] : []),
    ];

    return (
        <AdminLayout titleKey={titleKey}>
            <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
                <ListPanel
                    url={url}
                    rows={rows}
                    list={list}
                    columns={tableColumns}
                    rowKey={(row) => row.id}
                    searchHint={searchHint}
                    noResult={noResult}
                    editingId={editing?.id ?? null}
                    nav={nav}
                    actions={actions}
                    testId={testId}
                />
                <div className="min-w-0 space-y-4">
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
                              canWrite: canEdit,
                              list,
                              onClose: () => nav.open(null),
                              testId,
                          })
                        : canCreate
                          ? panel({ record: null, url, canWrite: canCreate, list, testId })
                          : null}
                </div>
            </div>
        </AdminLayout>
    );
}

/** Form state of a panel whose values are `T` (texts, lists, `"1"` / `"0"` switches and the `store_id` of a new
 * record). `address` names another place to post to for some values; a typed `current_password` never outlives an answer. */
export function useContentForm<T extends FormDataType<T> & { store_id: string }>(
    initial: T,
    args: PanelArgs<unknown>,
    address: (data: T) => string = () => args.url,
) {
    const form = useForm<T>(initial);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, list: postedListState(args.list) }));
        const forgetPassword = () => {
            if ('current_password' in initial) form.setData((data) => ({ ...data, current_password: '' }));
        };
        form.post(address(form.data), {
            preserveScroll: true,
            onSuccess: () => (args.record ? forgetPassword() : form.reset()),
            onError: forgetPassword,
        });
    };
    return { form, submit, errors: form.errors as Partial<Record<string, string>> };
}

type ContentPanelProps = {
    args: PanelArgs<unknown>;
    titleAdd: string;
    titleEdit: string;
    stores: { value: string; label: string }[] | null;
    storeId: string;
    storeError?: string;
    onStore: (value: string) => void;
    busy: boolean;
    onSubmit: (event: FormEvent) => void;
    /** Buttons beside Cancel (the duplicate of a saved page). */
    extraActions?: ReactNode;
    children: ReactNode;
};

/** Card of an add / edit form: store choice of a new record, fields, submit. */
export function ContentPanel({
    args,
    titleAdd,
    titleEdit,
    stores,
    storeId,
    storeError,
    onStore,
    busy,
    onSubmit,
    extraActions,
    children,
}: ContentPanelProps) {
    const t = useT();
    const { record, canWrite, onClose, testId } = args;
    const prefix = record ? 'edit' : 'add';
    return (
        <Card
            title={record ? titleEdit : titleAdd}
            testId={testId(prefix)}
            actions={
                <div className="flex gap-2">
                    {extraActions}
                    {onClose ? (
                        <Button variant="ghost" onClick={onClose} testId={testId('edit-close')}>
                            {t('action.confirm_cancel')}
                        </Button>
                    ) : null}
                </div>
            }
        >
            <form onSubmit={onSubmit} noValidate className="space-y-4">
                {!record && stores ? (
                    <StorePicker
                        label={t('admin.front_admin.choose_store')}
                        stores={stores}
                        value={storeId}
                        error={storeError}
                        onChange={onStore}
                        testId={testId('add-store')}
                    />
                ) : null}
                {children}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={busy} testId={testId(`${prefix}-submit`)}>
                            {record ? t('action.save') : t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}
