/**
 * Webhooks of the API screen: where events of the shop are sent, which kinds, and how the last sends went. Shown to
 * administrators only. The signing key is shown once, right after it was made.
 *
 * AI-DLC: unit api-sync · story US-api-sync-webhook-register
 * @aidlc-unit api-sync
 * @aidlc-story US-api-sync-webhook-register
 * @aidlc-story US-api-sync-webhook-delivery
 */

import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { useT } from '../lib/i18n';
import { Button } from './Button';
import { Card, EmptyState, SwitchBadge } from './Card';
import { CheckboxList } from './CheckboxList';
import { ConfirmDialog } from './ConfirmDialog';
import { Checkbox, TextField } from './form';

type Delivery = {
    id: number;
    kind: string | null;
    event_id: number;
    status: 'pending' | 'delivered' | 'failed';
    attempts: number;
    next_attempt_at: string | null;
    last_status_code: number | null;
    last_error: string | null;
    updated_at: string | null;
};
type Webhook = {
    id: number;
    url: string;
    event_types: string[];
    active: boolean;
    auto_disabled: boolean;
    deliveries: Delivery[];
};
/** What the server tells of the webhooks. */
export type WebhooksData = { items: Webhook[]; types: string[] };

type ApiWebhooksProps = {
    data: WebhooksData;
    /** Address of the webhook forms. */
    url: string;
    /** Whether events are being recorded: without them nothing is sent. */
    recording: boolean;
    newSecret: unknown;
};

/** `data-testid` of an element of the webhooks. */
const testId = (element: string) => `api-webhook-${element}`;
/** `value` as the lists of the admin area show a time. */
const shownTime = (value: string | null) => value?.slice(0, 16).replace('T', ' ') ?? '—';

/** What waits for a yes. */
type Asked = { action: 'delete' | 'secret'; id: number };

/** The webhooks: the list, the form and the last deliveries. */
export function ApiWebhooks({ data, url, recording, newSecret }: ApiWebhooksProps) {
    const t = useT();
    const [editing, setEditing] = useState<Webhook | null>(null);
    const [asked, setAsked] = useState<Asked | null>(null);
    const [history, setHistory] = useState<number | null>(null);
    const shown = data.items.find((webhook) => webhook.id === history);
    const confirm = ({ action, id }: Asked) =>
        router.post(
            `${url}/${id}/${action}`,
            {},
            {
                preserveScroll: true,
                onSuccess: () => setEditing(null),
                onFinish: () => setAsked(null),
            },
        );
    return (
        <>
            <Card title={t('admin.api_webhook.title')} hint={t('admin.api_webhook.help')} testId={testId('list')}>
                {typeof newSecret === 'string' ? <NewSecret value={newSecret} /> : null}
                {recording ? null : (
                    <p className="mb-4 text-sm text-amber-800 dark:text-amber-200" data-testid={testId('log-off')}>
                        {t('admin.api_webhook.log_off')}
                    </p>
                )}
                {data.items.length === 0 ? (
                    <EmptyState message={t('admin.api_webhook.empty')} testId={testId('empty')} />
                ) : (
                    <WebhookTable
                        webhooks={data.items}
                        history={history}
                        onEdit={setEditing}
                        onAsk={setAsked}
                        onHistory={(id) => setHistory(history === id ? null : id)}
                    />
                )}
                {shown ? <Deliveries webhook={shown} /> : null}
            </Card>
            <WebhookForm
                key={editing?.id ?? 'new'}
                editing={editing}
                types={data.types}
                url={url}
                onDone={() => setEditing(null)}
            />
            <ConfirmDialog
                open={asked !== null}
                message={t(
                    asked?.action === 'secret'
                        ? 'admin.api_webhook.regenerate_confirm'
                        : 'admin.api_webhook.delete_confirm',
                )}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                testId={testId('confirm')}
                onConfirm={() => asked && confirm(asked)}
                onCancel={() => setAsked(null)}
            />
        </>
    );
}

/** The signing key just made, to copy now or never. */
function NewSecret({ value }: { value: string }) {
    const t = useT();
    return (
        <div
            role="status"
            className="mb-4 space-y-2 rounded border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
        >
            <p>{t('admin.api_webhook.secret_once')}</p>
            <code className="block font-mono break-all select-all" data-testid={testId('secret-once')}>
                {value}
            </code>
        </div>
    );
}

type WebhookTableProps = {
    webhooks: Webhook[];
    history: number | null;
    onEdit: (webhook: Webhook) => void;
    onAsk: (asked: Asked) => void;
    onHistory: (id: number) => void;
};

/** The webhooks. */
function WebhookTable({ webhooks, history, onEdit, onAsk, onHistory }: WebhookTableProps) {
    const t = useT();
    const heading = (name: string) => t(`admin.api_webhook.${name}`);
    return (
        <div className="-mx-4 overflow-x-auto">
            <table className="stack-table">
                <thead>
                    <tr>
                        <th>{heading('url')}</th>
                        <th>{heading('event_types')}</th>
                        <th>{heading('status')}</th>
                        <th />
                    </tr>
                </thead>
                <tbody>
                    {webhooks.map((webhook) => (
                        <tr key={webhook.id} data-testid={testId('row')} data-id={webhook.id}>
                            <td className="font-mono text-xs break-all">{webhook.url}</td>
                            <td data-label={heading('event_types')} className="font-mono text-xs">
                                {webhook.event_types.join(', ')}
                            </td>
                            <td data-label={heading('status')}>
                                <SwitchBadge
                                    on={webhook.active}
                                    label={t(`admin.api_connection.${webhook.active ? 'on' : 'off'}`)}
                                />
                                {webhook.auto_disabled ? (
                                    <p
                                        className="mt-1 text-xs text-red-700 dark:text-red-300"
                                        data-testid={testId('auto-disabled')}
                                    >
                                        {heading('auto_disabled')}
                                    </p>
                                ) : null}
                            </td>
                            <td className="end">
                                <span className="inline-flex flex-wrap justify-end gap-2">
                                    <Button
                                        variant="secondary"
                                        size="sm"
                                        aria-expanded={history === webhook.id}
                                        onClick={() => onHistory(webhook.id)}
                                        testId={testId('history')}
                                    >
                                        {heading('deliveries')}
                                    </Button>
                                    <Button
                                        variant="secondary"
                                        size="sm"
                                        onClick={() => onAsk({ action: 'secret', id: webhook.id })}
                                        testId={testId('secret')}
                                    >
                                        {heading('new_secret')}
                                    </Button>
                                    <Button
                                        variant="secondary"
                                        size="sm"
                                        onClick={() => onEdit(webhook)}
                                        testId={testId('edit')}
                                    >
                                        {t('action.edit')}
                                    </Button>
                                    <Button
                                        variant="danger"
                                        size="sm"
                                        onClick={() => onAsk({ action: 'delete', id: webhook.id })}
                                        testId={testId('delete')}
                                    >
                                        {t('action.delete')}
                                    </Button>
                                </span>
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** The last deliveries of a webhook. */
function Deliveries({ webhook }: { webhook: Webhook }) {
    const t = useT();
    const heading = (name: string) => t(`admin.api_webhook.${name}`);
    return (
        <section className="mt-4 space-y-2" data-testid={testId('deliveries')}>
            <h3 className="text-sm font-medium">
                {heading('deliveries')} <span className="font-mono text-xs break-all">{webhook.url}</span>
            </h3>
            {webhook.deliveries.length === 0 ? (
                <EmptyState message={heading('deliveries_empty')} testId={testId('deliveries-empty')} />
            ) : (
                <div className="-mx-4 overflow-x-auto">
                    <table className="stack-table">
                        <thead>
                            <tr>
                                <th>{heading('event')}</th>
                                <th>{heading('result')}</th>
                                <th>{heading('attempts')}</th>
                                <th>{heading('answer')}</th>
                                <th>{heading('time')}</th>
                                <th>{heading('next_attempt')}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {webhook.deliveries.map((delivery) => (
                                <tr key={delivery.id} data-testid={testId('delivery')} data-status={delivery.status}>
                                    <td className="font-mono text-xs">
                                        #{delivery.event_id} {delivery.kind ?? ''}
                                    </td>
                                    <td data-label={heading('result')}>{heading(`delivery_${delivery.status}`)}</td>
                                    <td data-label={heading('attempts')}>{delivery.attempts}</td>
                                    <td data-label={heading('answer')} className="font-mono text-xs">
                                        {delivery.last_error ?? delivery.last_status_code ?? '—'}
                                    </td>
                                    <td data-label={heading('time')}>{shownTime(delivery.updated_at)}</td>
                                    <td data-label={heading('next_attempt')}>{shownTime(delivery.next_attempt_at)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </section>
    );
}

type WebhookFormProps = { editing: Webhook | null; types: string[]; url: string; onDone: () => void };

/** The form of a new webhook, or of the one being changed. */
function WebhookForm({ editing, types, url, onDone }: WebhookFormProps) {
    const t = useT();
    const form = useForm({
        url: editing?.url ?? '',
        event_types: editing?.event_types ?? [],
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
        <Card title={t(editing ? 'admin.api_webhook.edit' : 'admin.api_webhook.create')} testId={testId('form')}>
            <form onSubmit={submit} className="space-y-4" noValidate>
                <TextField
                    label={t('admin.api_webhook.url')}
                    name="url"
                    type="url"
                    value={form.data.url}
                    error={form.errors.url}
                    onChange={(value) => form.setData('url', value)}
                    autoComplete="off"
                    testId={testId('url')}
                />
                <CheckboxList
                    label={t('admin.api_webhook.event_types')}
                    choices={types.map((type) => ({ id: type, label: type }))}
                    selected={form.data.event_types}
                    onChange={(selected) => form.setData('event_types', selected)}
                    filterPlaceholder={t('admin.api_webhook.event_types')}
                    emptyLabel={t('admin.api_webhook.no_types')}
                    error={form.errors.event_types}
                    testId={testId('types')}
                />
                <Checkbox
                    label={t('admin.api_webhook.status')}
                    name="active"
                    checked={form.data.active}
                    onChange={(checked) => form.setData('active', checked)}
                    testId={testId('active')}
                />
                <div className="flex justify-end gap-2">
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
