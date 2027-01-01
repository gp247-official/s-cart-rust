/**
 * API screen (`core::api/Connections`): the switches of the REST API and the applications that may call it. A key is shown
 * once, right after it was made; the server keeps only its digest.
 *
 * AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
 * @aidlc-unit compat-foundation
 * @aidlc-story US-CMP-api-admin-switch
 * @aidlc-story US-CMP-api-connection-key-hashing
 * @aidlc-story US-CMP-api-docs-link-from-admin
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { ApiWebhooks, type WebhooksData } from '../../components/ApiWebhooks';
import { Button, ButtonLink } from '../../components/Button';
import { Card, EmptyState, SwitchBadge } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { Checkbox, TextField } from '../../components/form';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

type Switch = { name: string; label: string; on: boolean; prefix: string | null };
type Connection = {
    id: number;
    description: string;
    name: string;
    expire: string | null;
    last_active: string | null;
    active: boolean;
    has_key: boolean;
};
type ConnectionsProps = {
    switches: Switch[];
    server_on: boolean;
    connections: Connection[];
    /** Null for whoever is not an administrator. */
    webhooks: WebhooksData | null;
    guide: string;
};

/** What to know before turning a switch. */
const SWITCH_HELP: Record<string, string> = {
    api_v2_core: 'admin.api_connection.switch_core_help',
    api_event_log: 'admin.api_connection.event_log_help',
};

/** `data-testid` of an element of the screen. */
const testId = (element: string) => `api-connection-${element}`;

/** API page. */
export default function Connections({ switches, server_on, connections, webhooks, guide }: ConnectionsProps) {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const url = adminUrl('/api_connection', page.props.app.adminPrefix);
    const canWrite = useCan('POST', url);
    const [editing, setEditing] = useState<Connection | null>(null);
    const [removing, setRemoving] = useState<Connection | null>(null);
    const newKey = page.flash?.api_key;
    const remove = (id: number) =>
        router.post(
            `${url}/${id}/delete`,
            {},
            {
                preserveScroll: true,
                onSuccess: () => setEditing(null),
                onFinish: () => setRemoving(null),
            },
        );
    return (
        <AdminLayout titleKey="admin.menu_titles.api_manager">
            {typeof newKey === 'string' ? <NewKey value={newKey} /> : null}
            <Card
                title={t('admin.api_connection.switch_all')}
                hint={t('admin.api_connection.switch_help')}
                testId={testId('switches')}
                actions={
                    <ButtonLink
                        href={guide}
                        target="_blank"
                        rel="noopener noreferrer"
                        size="sm"
                        testId={testId('docs-link')}
                    >
                        {t('admin.api_connection.docs_guide')}
                    </ButtonLink>
                }
            >
                <Switches switches={switches} url={`${url}/switch`} locked={!server_on || !canWrite} />
                {server_on ? null : (
                    <p
                        role="alert"
                        className="mt-4 text-sm text-red-700 dark:text-red-300"
                        data-testid={testId('switch-locked')}
                    >
                        {t('admin.api_connection.switch_locked')}
                    </p>
                )}
            </Card>
            {canWrite ? (
                <ConnectionForm
                    key={editing?.id ?? 'new'}
                    editing={editing}
                    url={url}
                    onDone={() => setEditing(null)}
                />
            ) : null}
            <Card title={t('admin.api_connection.list')} testId={testId('list')}>
                {connections.length === 0 ? (
                    <EmptyState message={t('admin.api_connection.empty')} testId={testId('empty')} />
                ) : (
                    <ConnectionTable
                        connections={connections}
                        canWrite={canWrite}
                        onEdit={setEditing}
                        onRemove={setRemoving}
                    />
                )}
            </Card>
            {webhooks ? (
                <ApiWebhooks
                    data={webhooks}
                    url={adminUrl('/api_webhook', page.props.app.adminPrefix)}
                    recording={switches.some((item) => item.name === 'api_event_log' && item.on)}
                    newSecret={page.flash?.webhook_secret}
                />
            ) : null}
            <ConfirmDialog
                open={removing !== null}
                message={t('admin.api_connection.delete_confirm')}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                testId={testId('delete-confirm')}
                onConfirm={() => removing && remove(removing.id)}
                onCancel={() => setRemoving(null)}
            />
        </AdminLayout>
    );
}

/** The key just made, to copy now or never. */
function NewKey({ value }: { value: string }) {
    const t = useT();
    return (
        <div
            role="status"
            className="space-y-2 rounded border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
        >
            <p>{t('admin.api_connection.apikey_once')}</p>
            <code className="block font-mono break-all select-all" data-testid={testId('key-once')}>
                {value}
            </code>
        </div>
    );
}

/** One checkbox per switch, each saved as soon as it is turned. */
function Switches({ switches, url, locked }: { switches: Switch[]; url: string; locked: boolean }) {
    const t = useT();
    const [busy, setBusy] = useState(false);
    const turn = (name: string, on: boolean) =>
        router.post(
            url,
            { name, on },
            { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) },
        );
    return (
        <fieldset disabled={locked || busy} className="space-y-4">
            {switches.map((item) => (
                <div key={item.name} className="space-y-1">
                    <Checkbox
                        label={t(item.label)}
                        name={item.name}
                        checked={item.on}
                        onChange={(on) => turn(item.name, on)}
                        testId={testId(`switch-${item.name}`)}
                    />
                    {item.prefix ? (
                        <p className="pl-6 font-mono text-xs text-gray-500 dark:text-gray-400">{item.prefix}</p>
                    ) : null}
                    {SWITCH_HELP[item.name] ? (
                        <p className="pl-6 text-xs text-gray-500 dark:text-gray-400">{t(SWITCH_HELP[item.name])}</p>
                    ) : null}
                </div>
            ))}
        </fieldset>
    );
}

type ConnectionFormProps = { editing: Connection | null; url: string; onDone: () => void };

/** The form of a new connection, or of the one being changed. */
function ConnectionForm({ editing, url, onDone }: ConnectionFormProps) {
    const t = useT();
    const form = useForm({
        description: editing?.description ?? '',
        name: editing?.name ?? '',
        apikey: '',
        make_key: false,
        expire: editing?.expire ?? '',
        active: editing?.active ?? true,
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(editing ? `${url}/${editing.id}` : url, {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                onDone();
            },
        });
    };
    return (
        <Card title={t(editing ? 'admin.api_connection.edit' : 'admin.api_connection.create')} testId={testId('form')}>
            <form onSubmit={submit} className="grid gap-4 sm:grid-cols-2" noValidate>
                <TextField
                    label={t('admin.api_connection.description')}
                    name="description"
                    value={form.data.description}
                    error={form.errors.description}
                    onChange={(value) => form.setData('description', value)}
                    testId={testId('description')}
                />
                <TextField
                    label={t('admin.api_connection.connection')}
                    name="name"
                    value={form.data.name}
                    error={form.errors.name}
                    onChange={(value) => form.setData('name', value)}
                    autoComplete="off"
                    testId={testId('name')}
                />
                <div className="space-y-2">
                    <TextField
                        label={t('admin.api_connection.apikey')}
                        name="apikey"
                        value={form.data.apikey}
                        error={form.errors.apikey}
                        onChange={(value) => form.setData('apikey', value)}
                        disabled={form.data.make_key}
                        autoComplete="off"
                        testId={testId('apikey')}
                    />
                    {editing ? (
                        <>
                            <p className="text-xs text-gray-500 dark:text-gray-400">
                                {t('admin.api_connection.apikey_keep_hint')}
                            </p>
                            <Checkbox
                                label={t('admin.api_connection.make_key')}
                                name="make_key"
                                checked={form.data.make_key}
                                onChange={(checked) => form.setData('make_key', checked)}
                                testId={testId('make-key')}
                            />
                        </>
                    ) : (
                        <p className="text-xs text-gray-500 dark:text-gray-400">
                            {t('admin.api_connection.apikey_new_hint')}
                        </p>
                    )}
                </div>
                <div className="space-y-4">
                    <TextField
                        label={t('admin.api_connection.expire')}
                        name="expire"
                        type="date"
                        value={form.data.expire}
                        error={form.errors.expire}
                        onChange={(value) => form.setData('expire', value)}
                        testId={testId('expire')}
                    />
                    <Checkbox
                        label={t('admin.api_connection.status')}
                        name="active"
                        checked={form.data.active}
                        onChange={(checked) => form.setData('active', checked)}
                        testId={testId('active')}
                    />
                </div>
                <div className="flex justify-end gap-2 sm:col-span-2">
                    {editing ? (
                        <Button variant="secondary" onClick={onDone} testId={testId('cancel')}>
                            {t('action.confirm_cancel')}
                        </Button>
                    ) : null}
                    <Button type="submit" busy={form.processing} testId={testId('submit')}>
                        {t('action.save')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

type ConnectionTableProps = {
    connections: Connection[];
    canWrite: boolean;
    onEdit: (connection: Connection) => void;
    onRemove: (connection: Connection) => void;
};

/** The connections. */
function ConnectionTable({ connections, canWrite, onEdit, onRemove }: ConnectionTableProps) {
    const t = useT();
    const heading = (name: string) => t(`admin.api_connection.${name}`);
    return (
        <div className="-mx-4 overflow-x-auto">
            <table className="stack-table">
                <thead>
                    <tr>
                        <th>{heading('connection')}</th>
                        <th>{heading('description')}</th>
                        <th>{heading('expire')}</th>
                        <th>{heading('last_active')}</th>
                        <th>{heading('status')}</th>
                        <th />
                    </tr>
                </thead>
                <tbody>
                    {connections.map((connection) => (
                        <tr key={connection.id} data-testid={testId('row')} data-name={connection.name}>
                            <td className="font-mono text-xs">{connection.name}</td>
                            <td data-label={heading('description')}>{connection.description}</td>
                            <td data-label={heading('expire')}>{connection.expire ?? '—'}</td>
                            <td data-label={heading('last_active')}>
                                {connection.last_active?.slice(0, 16).replace('T', ' ') ?? '—'}
                            </td>
                            <td data-label={heading('status')}>
                                <SwitchBadge on={connection.active} label={heading(connection.active ? 'on' : 'off')} />
                            </td>
                            <td className="end">
                                {canWrite ? (
                                    <span className="inline-flex gap-2">
                                        <Button
                                            variant="secondary"
                                            size="sm"
                                            onClick={() => onEdit(connection)}
                                            testId={testId('edit')}
                                        >
                                            {t('action.edit')}
                                        </Button>
                                        <Button
                                            variant="danger"
                                            size="sm"
                                            onClick={() => onRemove(connection)}
                                            testId={testId('delete')}
                                        >
                                            {t('action.delete')}
                                        </Button>
                                    </span>
                                ) : null}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
