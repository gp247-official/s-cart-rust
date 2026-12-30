/**
 * Permissions (`core::rbac/Permissions`): the list of permissions beside a panel to add one or edit the open one.
 * Its `http_uri` is picked from the admin paths the installed crates declared ("View" = GET, "All actions" = ANY);
 * entries outside that list stay as custom lines and are kept when saving.
 *
 * AI-DLC: unit rbac · story US-RBAC-003
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-003
 * @aidlc-story US-RBAC-002
 * @aidlc-adr ADR-rbac-permission-route-picker
 * @aidlc-adr ADR-admin-shell-list-form-protocol
 */

import { useForm } from '@inertiajs/react';
import { type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import { CheckboxList, type CheckboxChoice } from '../../components/CheckboxList';
import { type TableColumn } from '../../components/DataTable';
import { FormField, Input, Textarea } from '../../components/fields';
import { ListPanel } from '../../components/ListPanel';
import { OwnPasswordField } from '../../components/OwnPasswordField';
import AdminLayout from '../../layouts/AdminLayout';
import { useAdministrator, useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { postedListState, useListState, type ListState, type Paginated } from '../../lib/list';

/** A permission of the list. */
type PermissionRow = { id: number; name: string; slug: string; http_uri: string | null };

/** The open permission, its entries split into picked and custom ones. */
type PermissionDetail = { id: number; name: string; slug: string; picked: string[]; custom: string[] };

/** An entry the picker offers. */
type PickerEntry = { value: string; method: 'GET' | 'ANY'; path: string };

type PermissionsProps = {
    rows: Paginated<PermissionRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    editing: PermissionDetail | null;
    editMissing: boolean;
    routes: PickerEntry[];
    limits: { name: number; slug: number; entries: number };
};

const testId = (element: string) => `rbac-permissions-${element}`;

/** The `http_uri` entries to post: picked ones, then custom lines. */
export function postedEntries(picked: string[], custom: string): string[] {
    const typed = custom
        .split(/[\n,]/)
        .map((line) => line.trim())
        .filter((line) => line !== '');
    return [...picked, ...typed];
}

/** Permissions page. */
export default function PermissionsPage(props: PermissionsProps) {
    const { rows, list, columns, searchHint, noResult, editing, editMissing } = props;
    const t = useT();
    const url = window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    // WHY: changing who may do what is reserved to administrators; the server refuses anyone else.
    const allowed = useCan('POST', url);
    const administrator = useAdministrator();
    const canWrite = allowed && administrator;
    const tableColumns: TableColumn<PermissionRow>[] = columns.map((column) => ({
        ...column,
        render: (row) =>
            column.key === 'http_uri' ? (
                <span className="font-mono text-xs break-all">{row.http_uri ?? ''}</span>
            ) : (
                row[column.key as 'name' | 'slug']
            ),
    }));

    return (
        <AdminLayout titleKey="admin.permission.title">
            <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
                <ListPanel
                    title={t('admin.permission.list')}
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
                    {editMissing ? (
                        <p
                            role="alert"
                            className="text-sm text-amber-700 dark:text-amber-300"
                            data-testid={testId('missing')}
                        >
                            {t('admin.list.record_missing')}
                        </p>
                    ) : null}
                    {editing ? (
                        <PermissionForm
                            key={editing.id}
                            {...props}
                            permission={editing}
                            url={`${url}/${editing.id}`}
                            canWrite={canWrite}
                            onClose={() => nav.open(null)}
                        />
                    ) : canWrite ? (
                        <PermissionForm key="new" {...props} permission={null} url={url} canWrite={canWrite} />
                    ) : null}
                </div>
            </div>
        </AdminLayout>
    );
}

type PermissionFormProps = PermissionsProps & {
    permission: PermissionDetail | null;
    url: string;
    canWrite: boolean;
    onClose?: () => void;
};

/** Add or edit panel of a permission. */
function PermissionForm({ permission, url, canWrite, onClose, list, routes, limits }: PermissionFormProps) {
    const t = useT();
    const prefix = permission ? 'edit' : 'add';
    const form = useForm({
        name: permission?.name ?? '',
        slug: permission?.slug ?? '',
        picked: permission?.picked ?? [],
        custom: (permission?.custom ?? []).join('\n'),
        current_password: '',
    });
    const choices: CheckboxChoice[] = routes.map((route) => ({
        id: route.value,
        label: `${route.method === 'GET' ? t('admin.rbac.read_only') : t('admin.rbac.all_methods')} · /${route.path}`,
        hint: route.value,
    }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            name: data.name,
            slug: data.slug,
            http_uri: postedEntries(data.picked, data.custom),
            list: postedListState(list),
            current_password: data.current_password,
        }));
        form.post(url, {
            preserveScroll: true,
            onSuccess: () => (permission ? form.reset('current_password') : form.reset()),
            onError: () => form.setData('current_password', ''),
        });
    };
    const errors = form.errors as Partial<Record<string, string>>;
    return (
        <Card
            title={permission ? t('admin.permission.form_edit') : t('admin.permission.form_new')}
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
                <FormField
                    id={`permission-${prefix}-name`}
                    label={t('admin.permission.name')}
                    error={errors.name}
                    testId={testId(`${prefix}-name`)}
                >
                    <Input
                        id={`permission-${prefix}-name`}
                        value={form.data.name}
                        maxLength={limits.name}
                        disabled={!canWrite}
                        invalid={Boolean(errors.name)}
                        onChange={(value) => form.setData('name', value)}
                        testId={testId(`${prefix}-name`)}
                    />
                </FormField>
                <FormField
                    id={`permission-${prefix}-slug`}
                    label={t('admin.permission.slug')}
                    hint={t('admin.rbac.slug_rule')}
                    error={errors.slug}
                    testId={testId(`${prefix}-slug`)}
                >
                    <Input
                        id={`permission-${prefix}-slug`}
                        value={form.data.slug}
                        maxLength={limits.slug}
                        disabled={!canWrite}
                        invalid={Boolean(errors.slug)}
                        onChange={(value) => form.setData('slug', value)}
                        testId={testId(`${prefix}-slug`)}
                    />
                </FormField>
                <CheckboxList
                    label={t('admin.permission.allowed_routes')}
                    choices={choices}
                    selected={form.data.picked}
                    onChange={(ids) => form.setData('picked', ids)}
                    filterPlaceholder={t('admin.permission.filter_routes')}
                    emptyLabel={t('admin.rbac.no_choices')}
                    disabled={!canWrite}
                    testId={testId(`${prefix}-routes`)}
                />
                <FormField
                    id={`permission-${prefix}-custom`}
                    label={t('admin.rbac.custom_entries')}
                    hint={t('admin.rbac.custom_entries_help')}
                    error={errors.http_uri}
                    testId={testId(`${prefix}-custom`)}
                >
                    <Textarea
                        id={`permission-${prefix}-custom`}
                        value={form.data.custom}
                        disabled={!canWrite}
                        invalid={Boolean(errors.http_uri)}
                        onChange={(value) => form.setData('custom', value)}
                        testId={testId(`${prefix}-custom`)}
                    />
                </FormField>
                {canWrite ? (
                    <OwnPasswordField
                        id={`permission-${prefix}`}
                        value={form.data.current_password}
                        hint={t('admin.own_password.permission_hint')}
                        error={errors.current_password}
                        testId={testId(`${prefix}-own-password`)}
                        onChange={(value) => form.setData('current_password', value)}
                    />
                ) : null}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId(`${prefix}-submit`)}>
                            {permission ? t('action.save') : t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}
