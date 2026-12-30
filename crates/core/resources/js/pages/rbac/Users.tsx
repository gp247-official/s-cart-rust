/**
 * Administrators (`core::rbac/Users`): the list of administrator accounts beside a panel to add one or edit the open
 * one — details, password (blank keeps it), status, roles and direct permissions. Guards (own account, last
 * administrator, administrator-only changes) are enforced by the server. One's own password is changed on its own
 * screen, which asks for the current one, and one's own email by another administrator. Saving asks for one's own
 * password again.
 *
 * AI-DLC: unit rbac · story US-RBAC-003
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-003
 * @aidlc-story US-RBAC-002
 * @aidlc-story US-RBAC-management-administrator-only
 * @aidlc-adr ADR-rbac-permission-route-picker
 * @aidlc-adr ADR-admin-shell-list-form-protocol
 */

import { Link, useForm, usePage } from '@inertiajs/react';
import { type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import { CheckboxList, type CheckboxChoice } from '../../components/CheckboxList';
import { type TableColumn } from '../../components/DataTable';
import { FormField, Input, Toggle } from '../../components/fields';
import { ListPanel } from '../../components/ListPanel';
import { OwnPasswordField } from '../../components/OwnPasswordField';
import AdminLayout from '../../layouts/AdminLayout';
import { useAdministrator, useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { postedListState, useListState, type ListState, type Paginated } from '../../lib/list';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

/** An account of the list. */
type UserRow = { id: string; username: string; name: string; email: string; status: number };

/** The open account. */
type UserDetail = {
    id: string;
    username: string;
    name: string;
    email: string;
    active: boolean;
    roleIds: string[];
    permissionIds: string[];
};

type UsersProps = {
    rows: Paginated<UserRow>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    editing: UserDetail | null;
    editMissing: boolean;
    self: string;
    roles: CheckboxChoice[];
    permissions: CheckboxChoice[];
    limits: { username: number; name: number; email: number };
};

const testId = (element: string) => `rbac-users-${element}`;

/** Administrators page. */
export default function UsersPage(props: UsersProps) {
    const { rows, list, columns, searchHint, noResult, editing, editMissing, self } = props;
    const t = useT();
    const url = window.location.pathname;
    const nav = useListState(url, list, editing?.id ?? null);
    // WHY: changing who may do what is reserved to administrators; the server refuses anyone else.
    const allowed = useCan('POST', url);
    const administrator = useAdministrator();
    const canWrite = allowed && administrator;
    const tableColumns: TableColumn<UserRow>[] = [
        ...columns.map((column) => ({
            ...column,
            render: (row: UserRow) => (
                <>
                    {row[column.key as 'username' | 'name' | 'email']}
                    {column.key === 'username' && row.id === self ? (
                        <span className="ml-1 text-xs text-gray-500 dark:text-gray-400">({t('admin.rbac.you')})</span>
                    ) : null}
                </>
            ),
        })),
        {
            key: 'status',
            label: t('admin.user.status'),
            render: (row: UserRow) => (row.status === 1 ? t('admin.user.active') : t('admin.user.inactive')),
        },
    ];

    return (
        <AdminLayout titleKey="admin.user.title">
            <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
                <ListPanel
                    title={t('admin.user.list')}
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
                        <UserForm
                            key={editing.id}
                            {...props}
                            account={editing}
                            url={`${url}/${editing.id}`}
                            canWrite={canWrite}
                            onClose={() => nav.open(null)}
                        />
                    ) : canWrite ? (
                        <UserForm key="new" {...props} account={null} url={url} canWrite={canWrite} />
                    ) : null}
                </div>
            </div>
        </AdminLayout>
    );
}

type UserFormProps = UsersProps & {
    account: UserDetail | null;
    url: string;
    canWrite: boolean;
    onClose?: () => void;
};

/** Add or edit panel of an account. */
function UserForm({ account, url, canWrite, onClose, list, roles, permissions, limits, self }: UserFormProps) {
    const t = useT();
    const { app } = usePage<AdminSharedProps>().props;
    const prefix = account ? 'edit' : 'add';
    const own = account?.id === self;
    const form = useForm({
        username: account?.username ?? '',
        name: account?.name ?? '',
        email: account?.email ?? '',
        password: '',
        active: account?.active ?? true,
        role_ids: account?.roleIds ?? [],
        permission_ids: account?.permissionIds ?? [],
        current_password: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            role_ids: data.role_ids.map(Number),
            permission_ids: data.permission_ids.map(Number),
            list: postedListState(list),
        }));
        form.post(url, {
            preserveScroll: true,
            onSuccess: () => (account ? form.reset('password', 'current_password') : form.reset()),
            onError: () => form.setData('current_password', ''),
        });
    };
    const errors = form.errors as Partial<Record<string, string>>;
    const field = (name: 'username' | 'name' | 'email', label: string, max: number, type = 'text') => (
        <FormField
            id={`user-${prefix}-${name}`}
            label={label}
            hint={name === 'email' && own ? t('admin.rbac.guard.own_email') : null}
            error={errors[name]}
            testId={testId(`${prefix}-${name}`)}
        >
            <Input
                id={`user-${prefix}-${name}`}
                type={type}
                value={form.data[name]}
                maxLength={max}
                disabled={!canWrite || (name === 'username' && account !== null) || (name === 'email' && own)}
                invalid={Boolean(errors[name])}
                onChange={(value) => form.setData(name, value)}
                testId={testId(`${prefix}-${name}`)}
            />
        </FormField>
    );
    return (
        <Card
            title={account ? t('admin.user.form_edit') : t('admin.user.form_new')}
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
                {field('username', t('admin.user.username'), limits.username)}
                {field('name', t('admin.user.name'), limits.name)}
                {field('email', t('admin.user.email'), limits.email, 'email')}
                <FormField
                    id={`user-${prefix}-password`}
                    label={t('admin.user.password')}
                    hint={own ? t('admin.rbac.guard.own_password') : account ? t('admin.user.password_keep') : null}
                    error={errors.password}
                    testId={testId(`${prefix}-password`)}
                >
                    <Input
                        id={`user-${prefix}-password`}
                        type="password"
                        autoComplete="new-password"
                        value={form.data.password}
                        disabled={!canWrite || own}
                        invalid={Boolean(errors.password)}
                        onChange={(value) => form.setData('password', value)}
                        testId={testId(`${prefix}-password`)}
                    />
                </FormField>
                {own ? (
                    <Link
                        href={adminUrl('/auth/change-password', app.adminPrefix)}
                        className="-mt-2 block text-sm text-brand-600 hover:underline dark:text-brand-400"
                        data-testid={testId('own-password-link')}
                    >
                        {t('admin.password_change')}
                    </Link>
                ) : null}
                <div>
                    <Toggle
                        id={`user-${prefix}-active`}
                        checked={form.data.active}
                        label={t('admin.user.active')}
                        disabled={!canWrite}
                        onChange={(checked) => form.setData('active', checked)}
                        testId={testId(`${prefix}-active`)}
                    />
                    {errors.active ? (
                        <p
                            className="text-sm text-red-600 dark:text-red-400"
                            data-testid={testId(`${prefix}-active-error`)}
                        >
                            {errors.active}
                        </p>
                    ) : null}
                </div>
                <CheckboxList
                    label={t('admin.user.roles')}
                    choices={roles}
                    selected={form.data.role_ids}
                    onChange={(ids) => form.setData('role_ids', ids)}
                    filterPlaceholder={t('admin.user.select_roles')}
                    emptyLabel={t('admin.user.no_roles')}
                    error={errors.role_ids}
                    disabled={!canWrite}
                    testId={testId(`${prefix}-roles`)}
                />
                <p className="-mt-2 text-xs text-gray-500 dark:text-gray-400">{t('admin.user.sole_role_hint')}</p>
                <CheckboxList
                    label={t('admin.user.permission')}
                    choices={permissions}
                    selected={form.data.permission_ids}
                    onChange={(ids) => form.setData('permission_ids', ids)}
                    filterPlaceholder={t('admin.user.select_permission')}
                    emptyLabel={t('admin.role.no_permissions')}
                    error={errors.permission_ids}
                    disabled={!canWrite}
                    testId={testId(`${prefix}-permissions`)}
                />
                {canWrite ? (
                    <OwnPasswordField
                        id={`user-${prefix}`}
                        value={form.data.current_password}
                        hint={t('admin.own_password.account_hint')}
                        error={errors.current_password}
                        testId={testId(`${prefix}-own-password`)}
                        onChange={(value) => form.setData('current_password', value)}
                    />
                ) : null}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId(`${prefix}-submit`)}>
                            {account ? t('action.save') : t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}
