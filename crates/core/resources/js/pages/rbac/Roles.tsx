/**
 * Roles (`core::rbac/Roles`): the list of roles beside a panel to add a role or edit the open one with its
 * permissions and administrators. Built-in roles keep their slug; the server enforces every guard.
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
import { FormField, Input } from '../../components/fields';
import { ListPanel } from '../../components/ListPanel';
import { OwnPasswordField } from '../../components/OwnPasswordField';
import AdminLayout from '../../layouts/AdminLayout';
import { useAdministrator, useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { postedListState, useListState, type ListState, type Paginated } from '../../lib/list';

/** A role of the list. */
type RoleRow = { id: number; name: string; slug: string };

/** The open role. */
type RoleDetail = RoleRow & { builtIn: boolean; permissionIds: string[]; userIds: string[] };

type RolesProps = {
    rows: Paginated<RoleRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    editing: RoleDetail | null;
    editMissing: boolean;
    permissions: CheckboxChoice[];
    users: CheckboxChoice[];
    limits: { name: number; slug: number };
};

const testId = (element: string) => `rbac-roles-${element}`;

/** Roles page. */
export default function RolesPage(props: RolesProps) {
    const { rows, list, columns, searchHint, noResult, editing, editMissing } = props;
    const t = useT();
    const url = window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    // WHY: changing who may do what is reserved to administrators; the server refuses anyone else.
    const allowed = useCan('POST', url);
    const administrator = useAdministrator();
    const canWrite = allowed && administrator;
    const tableColumns: TableColumn<RoleRow>[] = columns.map((column) => ({
        ...column,
        render: (row) => row[column.key as 'name' | 'slug'],
    }));

    return (
        <AdminLayout titleKey="admin.role.list">
            <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
                <ListPanel
                    title={t('admin.role.list')}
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
                        <RoleForm
                            key={editing.id}
                            {...props}
                            role={editing}
                            url={`${url}/${editing.id}`}
                            canWrite={canWrite}
                            onClose={() => nav.open(null)}
                        />
                    ) : canWrite ? (
                        <RoleForm key="new" {...props} role={null} url={url} canWrite={canWrite} />
                    ) : null}
                </div>
            </div>
        </AdminLayout>
    );
}

type RoleFormProps = RolesProps & {
    role: RoleDetail | null;
    url: string;
    canWrite: boolean;
    onClose?: () => void;
};

/** Add or edit panel of a role. */
function RoleForm({ role, url, canWrite, onClose, list, permissions, users, limits }: RoleFormProps) {
    const t = useT();
    const prefix = role ? 'edit' : 'add';
    const form = useForm({
        name: role?.name ?? '',
        slug: role?.slug ?? '',
        permission_ids: role?.permissionIds ?? [],
        user_ids: role?.userIds ?? [],
        current_password: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            permission_ids: data.permission_ids.map(Number),
            list: postedListState(list),
        }));
        form.post(url, {
            preserveScroll: true,
            onSuccess: () => (role ? form.reset('current_password') : form.reset()),
            onError: () => form.setData('current_password', ''),
        });
    };
    return (
        <Card
            title={role ? t('admin.role.form_edit') : t('admin.role.form_new')}
            hint={role?.builtIn ? t('admin.role.protected') : null}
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
                    id={`role-${prefix}-name`}
                    label={t('admin.role.name')}
                    error={form.errors.name}
                    testId={testId(`${prefix}-name`)}
                >
                    <Input
                        id={`role-${prefix}-name`}
                        value={form.data.name}
                        maxLength={limits.name}
                        disabled={!canWrite}
                        invalid={Boolean(form.errors.name)}
                        onChange={(value) => form.setData('name', value)}
                        testId={testId(`${prefix}-name`)}
                    />
                </FormField>
                <FormField
                    id={`role-${prefix}-slug`}
                    label={t('admin.role.slug')}
                    hint={t('admin.rbac.slug_rule')}
                    error={form.errors.slug}
                    testId={testId(`${prefix}-slug`)}
                >
                    <Input
                        id={`role-${prefix}-slug`}
                        value={form.data.slug}
                        maxLength={limits.slug}
                        disabled={!canWrite || Boolean(role?.builtIn)}
                        invalid={Boolean(form.errors.slug)}
                        onChange={(value) => form.setData('slug', value)}
                        testId={testId(`${prefix}-slug`)}
                    />
                </FormField>
                <CheckboxList
                    label={t('admin.role.permissions')}
                    choices={permissions}
                    selected={form.data.permission_ids}
                    onChange={(ids) => form.setData('permission_ids', ids)}
                    filterPlaceholder={t('admin.role.filter_permissions')}
                    emptyLabel={t('admin.role.no_permissions')}
                    error={form.errors.permission_ids}
                    disabled={!canWrite}
                    testId={testId(`${prefix}-permissions`)}
                />
                <CheckboxList
                    label={t('admin.role.users_in_role')}
                    choices={users}
                    selected={form.data.user_ids}
                    onChange={(ids) => form.setData('user_ids', ids)}
                    filterPlaceholder={t('admin.role.filter_users')}
                    emptyLabel={t('admin.role.no_users')}
                    error={form.errors.user_ids}
                    disabled={!canWrite}
                    testId={testId(`${prefix}-users`)}
                />
                {canWrite ? (
                    <OwnPasswordField
                        id={`role-${prefix}`}
                        value={form.data.current_password}
                        hint={t('admin.own_password.role_hint')}
                        error={form.errors.current_password}
                        testId={testId(`${prefix}-own-password`)}
                        onChange={(value) => form.setData('current_password', value)}
                    />
                ) : null}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId(`${prefix}-submit`)}>
                            {role ? t('action.save') : t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}
