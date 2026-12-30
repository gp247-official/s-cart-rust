/**
 * A payment request (`shop::payment/Request`, S-Cart PHP `PaymentRequestManager` panel): the form to create or change
 * it and, once saved, its money — movements, money recorded by hand ("Received" / "Paid"), cancel, payment link,
 * refunds through the gateway and from source payments. Buttons only help: the server checks every rule and
 * permission again.
 *
 * AI-DLC: unit payment-request · story US-payment-request-admin-screen
 * @aidlc-unit payment-request
 * @aidlc-story US-payment-request-admin-screen
 * @aidlc-story US-payment-request-public-pay-link
 * @aidlc-story US-payment-request-gateway-refund
 * @aidlc-story US-payment-request-refund-source
 * @aidlc-story US-payment-request-owner-validation
 * @aidlc-adr ADR-payment-request-admin-and-pay-page
 */

import { useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button, ButtonLink } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { FormField, Input, Select, Textarea } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import { fromLocalInput, shortTime, toLocalInput } from '../../payment/time';

type Option = { value: string; label: string };
type Purpose = Option & {
    directions: ('in' | 'out')[];
    subject: { types: Option[]; label: string; help: string | null } | null;
};
type Movement = {
    id: number;
    type: 'collect' | 'payout' | 'refund';
    amount: string;
    currency: string;
    gateway: string;
    gatewayRef: string | null;
    method: string;
    reference: string | null;
    paidAt: string | null;
    note: string | null;
    recorder: string | null;
    refundable: string | null;
};
type Source = { gateway: string; gateway_ref: string; refundable: string; label: string };
type Detail = {
    row: {
        id: number;
        direction: 'in' | 'out';
        amount: string;
        currency: string;
        settledAmount: string;
        status: string;
        purpose: string;
        subjectType: string | null;
        subjectId: string | null;
        partyName: string | null;
        partyEmail: string | null;
        partyPhone: string | null;
        description: string | null;
        expiresAt: string | null;
        createdAt: string | null;
        cancelledAt: string | null;
    };
    displayStatus: string;
    purposeLabel: string;
    purposeAvailable: boolean;
    outstanding: string;
    locked: boolean;
    creator: string | null;
    canceller: string | null;
    subject: { label: string; url: string | null } | null;
    publicUrl: string | null;
    linkAllowed: boolean;
    movements: Movement[];
    sources: Source[];
    urls: { update: string; manual: string; cancel: string; link: string; refund: string; sourceRefund: string };
};
type RequestProps = {
    form: {
        purposes: Purpose[];
        currencies: Option[] | null;
        defaultCurrency: string | null;
        stores: Option[] | null;
        urls: { index: string; store: string; create: string };
    };
    request: Detail | null;
    canSettleOut: boolean;
};

const TEST = 'payment-request';

/** Due time a week from now, for a new request to collect (as the PHP form; none for paying out). */
function inAWeek(): string {
    return toLocalInput(new Date(Date.now() + 7 * 86_400_000));
}

/** First subject type a purpose names (filled in when it names one or more). */
function firstType(purpose: Purpose | undefined): string {
    return purpose?.subject?.types[0]?.value ?? '';
}

/** Payment request page. */
export default function RequestPage({ form: options, request, canSettleOut }: RequestProps) {
    const t = useT();
    const row = request?.row ?? null;
    return (
        <AdminLayout
            titleKey="admin.payment_request.title"
            back={{ href: options.urls.index, label: t('admin.payment_request.title'), testId: `${TEST}-list-link` }}
            heading={
                request && row
                    ? `#${row.id} · ${request.purposeLabel} · ${t(`admin.payment_request.status_${request.displayStatus}`)}`
                    : t('admin.payment_request.new')
            }
            summary={
                request && row ? (
                    <p className="text-sm text-gray-600 dark:text-gray-300" data-testid={`${TEST}-audit`}>
                        {`${t('admin.payment_request.audit_created')} ${request.creator ?? '—'} · ${shortTime(row.createdAt)}`}
                        {row.cancelledAt &&
                            ` · ${t('admin.payment_request.audit_cancelled')} ${request.canceller ?? '—'} · ${shortTime(row.cancelledAt)}`}
                    </p>
                ) : null
            }
            actions={
                request && row ? (
                    <ButtonLink href={options.urls.create} testId={`${TEST}-back`}>
                        {t('admin.payment_request.new')}
                    </ButtonLink>
                ) : null
            }
        >
            <div className="space-y-4">
                <RequestForm options={options} request={request} />
                {request && (
                    <>
                        <Movements request={request} canSettleOut={canSettleOut} />
                        <ManualEntry request={request} canSettleOut={canSettleOut} />
                        <PaymentLink request={request} />
                        {request.row.direction === 'out' && canSettleOut && request.sources.length > 0 && (
                            <Sources request={request} />
                        )}
                        <CancelRequest request={request} />
                    </>
                )}
            </div>
        </AdminLayout>
    );
}

/** The create / change form. */
function RequestForm({ options, request }: { options: RequestProps['form']; request: Detail | null }) {
    const t = useT();
    const row = request?.row;
    const form = useForm({
        direction: row?.direction ?? 'in',
        purpose: row?.purpose ?? options.purposes[0]?.value ?? '',
        amount: row?.amount ?? '',
        currency: row?.currency ?? options.defaultCurrency ?? '',
        subject_type: row ? (row.subjectType ?? '') : firstType(options.purposes[0]),
        subject_id: row?.subjectId ?? '',
        party_name: row?.partyName ?? '',
        party_email: row?.partyEmail ?? '',
        party_phone: row?.partyPhone ?? '',
        description: row?.description ?? '',
        expires_at: row ? toLocalInput(row.expiresAt) : inAWeek(),
        store_id: '',
    });
    const errors = form.errors as Record<string, string | undefined>;
    const locked = request?.locked ?? false;
    const purposes = options.purposes.filter((p) => p.directions.includes(form.data.direction as 'in' | 'out'));
    const purpose = options.purposes.find((p) => p.value === form.data.purpose);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, expires_at: fromLocalInput(data.expires_at) }));
        form.post(request ? request.urls.update : options.urls.store, { preserveScroll: true });
    };
    const field = (name: keyof typeof form.data, label: string, max: number, testId: string) => (
        <FormField id={`pr-${name}`} label={label} error={errors[name]} testId={`${testId}-field`}>
            <Input
                id={`pr-${name}`}
                value={String(form.data[name])}
                maxLength={max}
                invalid={Boolean(errors[name])}
                testId={testId}
                onChange={(value) => form.setData(name, value)}
            />
        </FormField>
    );
    return (
        <Card
            title={request ? t('admin.payment_request.save') : t('admin.payment_request.new')}
            testId={`${TEST}-form`}
        >
            <form className="grid gap-4 md:grid-cols-2" onSubmit={submit}>
                <FormField
                    id="pr-direction"
                    label={t('admin.payment_request.direction')}
                    error={errors.direction}
                    testId={`${TEST}-form-direction-field`}
                >
                    <Select
                        id="pr-direction"
                        value={form.data.direction}
                        disabled={locked}
                        options={[
                            { value: 'in', label: t('admin.payment_request.direction_in') },
                            { value: 'out', label: t('admin.payment_request.direction_out') },
                        ]}
                        testId={`${TEST}-form-direction`}
                        onChange={(direction) => {
                            const next = options.purposes.find((p) => p.directions.includes(direction as 'in' | 'out'));
                            form.setData({
                                ...form.data,
                                direction: direction as 'in' | 'out',
                                purpose: next?.value ?? '',
                                subject_type: firstType(next),
                                expires_at: request ? form.data.expires_at : direction === 'in' ? inAWeek() : '',
                            });
                        }}
                    />
                </FormField>
                <FormField
                    id="pr-purpose"
                    label={t('admin.payment_request.purpose')}
                    error={errors.purpose}
                    testId={`${TEST}-form-purpose-field`}
                >
                    <Select
                        id="pr-purpose"
                        value={form.data.purpose}
                        disabled={locked}
                        options={purposes}
                        testId={`${TEST}-form-purpose`}
                        onChange={(value) =>
                            form.setData({
                                ...form.data,
                                purpose: value,
                                subject_type: firstType(options.purposes.find((p) => p.value === value)),
                            })
                        }
                    />
                </FormField>
                {purpose?.subject && purpose.subject.types.length > 1 && (
                    <FormField
                        id="pr-subject-type"
                        label={t('admin.payment_request.subject_type')}
                        error={errors.subject_type}
                        testId={`${TEST}-form-subject-type-field`}
                    >
                        <Select
                            id="pr-subject-type"
                            value={form.data.subject_type}
                            disabled={locked}
                            options={purpose.subject.types}
                            testId={`${TEST}-form-subject-type`}
                            onChange={(value) => form.setData('subject_type', value)}
                        />
                    </FormField>
                )}
                <FormField
                    id="pr-subject"
                    label={purpose?.subject?.label ?? t('admin.payment_request.subject')}
                    hint={purpose?.subject?.help ?? request?.subject?.label ?? null}
                    error={errors.subject_id}
                    testId={`${TEST}-form-subject-field`}
                >
                    <Input
                        id="pr-subject"
                        value={form.data.subject_id}
                        maxLength={64}
                        disabled={locked}
                        required={Boolean(purpose?.subject)}
                        testId={`${TEST}-form-subject`}
                        onChange={(value) => form.setData('subject_id', value)}
                    />
                </FormField>
                <FormField
                    id="pr-amount"
                    label={t('admin.payment_request.amount')}
                    error={errors.amount}
                    testId={`${TEST}-form-amount-field`}
                >
                    <Input
                        id="pr-amount"
                        value={form.data.amount}
                        inputMode="decimal"
                        disabled={locked}
                        testId={`${TEST}-form-amount`}
                        onChange={(value) => form.setData('amount', value)}
                    />
                </FormField>
                <FormField
                    id="pr-currency"
                    label={t('admin.payment_request.currency')}
                    error={errors.currency}
                    testId={`${TEST}-form-currency-field`}
                >
                    {options.currencies ? (
                        <Select
                            id="pr-currency"
                            value={form.data.currency}
                            options={options.currencies}
                            disabled={locked}
                            testId={`${TEST}-form-currency`}
                            onChange={(value) => form.setData('currency', value)}
                        />
                    ) : (
                        <Input
                            id="pr-currency"
                            value={form.data.currency}
                            maxLength={3}
                            disabled={locked}
                            testId={`${TEST}-form-currency`}
                            onChange={(value) => form.setData('currency', value.toUpperCase())}
                        />
                    )}
                </FormField>
                {field('party_name', t('admin.payment_request.party_name'), 191, `${TEST}-form-party-name`)}
                {field('party_email', t('admin.payment_request.party_email'), 191, `${TEST}-form-party-email`)}
                {field('party_phone', t('admin.payment_request.party_phone'), 50, `${TEST}-form-party-phone`)}
                <FormField
                    id="pr-expires"
                    label={t('admin.payment_request.expires_at')}
                    error={errors.expires_at}
                    testId={`${TEST}-form-expires-field`}
                >
                    <Input
                        id="pr-expires"
                        type="datetime-local"
                        value={form.data.expires_at}
                        testId={`${TEST}-form-expires`}
                        onChange={(value) => form.setData('expires_at', value)}
                    />
                </FormField>
                {!request && options.stores && (
                    <FormField
                        id="pr-store"
                        label={t('admin.payment_request.store')}
                        error={errors.store_id}
                        testId={`${TEST}-form-store-field`}
                    >
                        <Select
                            id="pr-store"
                            value={form.data.store_id}
                            options={[{ value: '', label: '—' }, ...options.stores]}
                            testId={`${TEST}-form-store`}
                            onChange={(value) => form.setData('store_id', value)}
                        />
                    </FormField>
                )}
                <div className="md:col-span-2">
                    <FormField
                        id="pr-description"
                        label={t('admin.payment_request.description')}
                        error={errors.description}
                        testId={`${TEST}-form-description-field`}
                    >
                        <Textarea
                            id="pr-description"
                            value={form.data.description}
                            maxLength={5000}
                            testId={`${TEST}-form-description`}
                            onChange={(value) => form.setData('description', value)}
                        />
                    </FormField>
                </div>
                {locked && (
                    <p className="text-sm text-gray-500 dark:text-gray-400 md:col-span-2">
                        {t('admin.payment_request.locked_hint')}
                    </p>
                )}
                <div className="md:col-span-2">
                    <Button type="submit" busy={form.processing} testId={`${TEST}-save`}>
                        {t('admin.payment_request.save')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

/** Movements, with a refund per gateway collection. */
function Movements({ request, canSettleOut }: { request: Detail; canSettleOut: boolean }) {
    const t = useT();
    const [open, setOpen] = useState<number | null>(null);
    const refund = useForm({ movement_id: 0, refund_amount: '' });
    const errors = refund.errors as Record<string, string | undefined>;
    return (
        <Card title={t('admin.payment_request.movements')} testId={`${TEST}-movements`}>
            {request.movements.length === 0 ? (
                <EmptyState message={t('admin.payment_request.no_movement')} testId={`${TEST}-movements-empty`} />
            ) : (
                <ul className="divide-y divide-gray-100 text-sm dark:divide-gray-700">
                    {request.movements.map((m) => (
                        <li key={m.id} className="py-2" data-testid={`${TEST}-movement-item`}>
                            <div className="flex flex-wrap gap-x-4">
                                <span>{t(`admin.payment_request.movement_${m.type}`)}</span>
                                <span className="font-medium">
                                    {m.amount} {m.currency}
                                </span>
                                <span>
                                    {m.gateway === 'manual' ? t('admin.payment_request.gateway_manual') : m.gateway}
                                </span>
                                <span>{m.reference ?? m.gatewayRef ?? ''}</span>
                                <span>{shortTime(m.paidAt)}</span>
                                <span>{m.recorder ?? ''}</span>
                            </div>
                            {m.note && <p className="text-xs text-gray-500 dark:text-gray-400">{m.note}</p>}
                            {m.refundable !== null &&
                                Number(m.refundable) > 0 &&
                                canSettleOut &&
                                (open === m.id ? (
                                    <form
                                        className="mt-2 flex items-end gap-2"
                                        onSubmit={(event) => {
                                            event.preventDefault();
                                            refund.post(request.urls.refund, { preserveScroll: true });
                                        }}
                                    >
                                        <FormField
                                            id={`pr-refund-${m.id}`}
                                            label={t('admin.payment_request.refund_amount')}
                                            error={errors.refund_amount}
                                            testId={`${TEST}-refund-amount-field`}
                                        >
                                            <Input
                                                id={`pr-refund-${m.id}`}
                                                value={refund.data.refund_amount}
                                                inputMode="decimal"
                                                testId={`${TEST}-refund-amount`}
                                                onChange={(value) => refund.setData('refund_amount', value)}
                                            />
                                        </FormField>
                                        <Button
                                            type="submit"
                                            variant="danger"
                                            busy={refund.processing}
                                            testId={`${TEST}-refund-submit`}
                                        >
                                            {t('admin.payment_request.refund_submit')}
                                        </Button>
                                    </form>
                                ) : (
                                    <Button
                                        variant="secondary"
                                        testId={`${TEST}-refund-open`}
                                        onClick={() => {
                                            setOpen(m.id);
                                            refund.setData({ movement_id: m.id, refund_amount: m.refundable ?? '' });
                                        }}
                                    >
                                        {t('admin.payment_request.refund_open')}
                                    </Button>
                                ))}
                        </li>
                    ))}
                </ul>
            )}
        </Card>
    );
}

/** Money recorded by hand: "Received" for a request to collect, "Paid" (pay-out permission) to pay out. */
function ManualEntry({ request, canSettleOut }: { request: Detail; canSettleOut: boolean }) {
    const t = useT();
    const form = useForm({ amount: request.outstanding, reference: '', paid_at: '', note: '' });
    const errors = form.errors as Record<string, string | undefined>;
    const out = request.row.direction === 'out';
    const closed = ['settled', 'cancelled', 'expired'].includes(request.displayStatus) || !request.purposeAvailable;
    if (closed || (out && !canSettleOut)) {
        return out && !canSettleOut && !closed ? (
            <p className="text-sm text-gray-500 dark:text-gray-400" data-testid={`${TEST}-settle-out-hint`}>
                {t('admin.payment_request.settle_out_hint')}
            </p>
        ) : null;
    }
    return (
        <Card
            title={t(out ? 'admin.payment_request.manual_out' : 'admin.payment_request.manual_in')}
            testId={`${TEST}-manual`}
        >
            <form
                className="grid gap-4 md:grid-cols-3"
                onSubmit={(event) => {
                    event.preventDefault();
                    form.transform((data) => ({ ...data, paid_at: fromLocalInput(data.paid_at) }));
                    form.post(request.urls.manual, { preserveScroll: true });
                }}
            >
                <FormField
                    id="pr-manual-amount"
                    label={t('admin.payment_request.amount')}
                    error={errors.amount}
                    testId={`${TEST}-manual-amount-field`}
                >
                    <Input
                        id="pr-manual-amount"
                        value={form.data.amount}
                        inputMode="decimal"
                        testId={`${TEST}-manual-amount`}
                        onChange={(v) => form.setData('amount', v)}
                    />
                </FormField>
                <FormField
                    id="pr-manual-reference"
                    label={t('admin.payment_request.reference')}
                    error={errors.reference}
                    testId={`${TEST}-manual-reference-field`}
                >
                    <Input
                        id="pr-manual-reference"
                        value={form.data.reference}
                        maxLength={191}
                        testId={`${TEST}-manual-reference`}
                        onChange={(v) => form.setData('reference', v)}
                    />
                </FormField>
                <FormField
                    id="pr-manual-paid-at"
                    label={t('admin.payment_request.paid_at')}
                    error={errors.paid_at}
                    testId={`${TEST}-manual-paid-at-field`}
                >
                    <Input
                        id="pr-manual-paid-at"
                        type="datetime-local"
                        value={form.data.paid_at}
                        testId={`${TEST}-manual-paid-at`}
                        onChange={(v) => form.setData('paid_at', v)}
                    />
                </FormField>
                <div className="md:col-span-3">
                    <FormField
                        id="pr-manual-note"
                        label={t('admin.payment_request.note')}
                        error={errors.note}
                        testId={`${TEST}-manual-note-field`}
                    >
                        <Textarea
                            id="pr-manual-note"
                            value={form.data.note}
                            maxLength={2000}
                            rows={2}
                            testId={`${TEST}-manual-note`}
                            onChange={(v) => form.setData('note', v)}
                        />
                    </FormField>
                </div>
                <div className="md:col-span-3">
                    <Button
                        type="submit"
                        busy={form.processing}
                        disabled={form.processing}
                        testId={`${TEST}-record-manual`}
                    >
                        {t(out ? 'admin.payment_request.manual_out' : 'admin.payment_request.manual_in')}
                    </Button>
                    <p className="mt-1 text-xs text-gray-500 dark:text-gray-400" data-testid={`${TEST}-manual-hint`}>
                        {t('admin.payment_request.manual_hint')}
                    </p>
                </div>
            </form>
        </Card>
    );
}

/** The payment link of a request to collect. */
function PaymentLink({ request }: { request: Detail }) {
    const t = useT();
    const form = useForm({});
    const errors = form.errors as Record<string, string | undefined>;
    if (request.row.direction !== 'in') {
        return null;
    }
    const issue = () => form.post(request.urls.link, { preserveScroll: true });
    return (
        <Card title={t('admin.payment_request.link')} testId={`${TEST}-link`}>
            {request.publicUrl && (
                <Input
                    id="pr-public-url"
                    value={request.publicUrl}
                    readOnly
                    testId={`${TEST}-public-url`}
                    onChange={() => undefined}
                />
            )}
            {errors.link && (
                <p className="mt-2 text-sm text-red-600 dark:text-red-400" data-testid={`${TEST}-link-error`}>
                    {errors.link}
                </p>
            )}
            {request.linkAllowed ? (
                <div className="mt-2 flex items-center gap-3">
                    <Button variant="secondary" busy={form.processing} testId={`${TEST}-issue-link`} onClick={issue}>
                        {t(
                            request.publicUrl
                                ? 'admin.payment_request.reissue_link'
                                : 'admin.payment_request.issue_link',
                        )}
                    </Button>
                    {request.publicUrl && (
                        <span className="text-xs text-gray-500 dark:text-gray-400">
                            {t('admin.payment_request.link_hint')}
                        </span>
                    )}
                </div>
            ) : (
                !request.publicUrl && (
                    <p className="text-sm text-gray-500 dark:text-gray-400">
                        {t('admin.payment_request.link_unavailable')}
                    </p>
                )
            )}
        </Card>
    );
}

/** Payments the purpose owner holds that a gateway can refund. */
function Sources({ request }: { request: Detail }) {
    const t = useT();
    return (
        <Card title={t('admin.payment_request.sources')} testId={`${TEST}-sources`}>
            <ul className="space-y-3">
                {request.sources.map((s) => (
                    <SourceRow key={`${s.gateway}-${s.gateway_ref}`} request={request} source={s} />
                ))}
            </ul>
        </Card>
    );
}

/** One source payment with its own amount and a confirmation before money goes out. */
function SourceRow({ request, source }: { request: Detail; source: Source }) {
    const t = useT();
    const [asking, setAsking] = useState(false);
    const form = useForm({ gateway: source.gateway, gateway_ref: source.gateway_ref, source_amount: '' });
    const errors = form.errors as Record<string, string | undefined>;
    return (
        <li data-testid={`${TEST}-source-item`}>
            <form
                className="flex flex-wrap items-end gap-2"
                onSubmit={(event) => {
                    event.preventDefault();
                    setAsking(true);
                }}
            >
                <span className="text-sm">
                    {source.label} ({source.refundable} {request.row.currency})
                </span>
                <Input
                    id={`pr-source-${source.gateway}-${source.gateway_ref}`}
                    value={form.data.source_amount}
                    inputMode="decimal"
                    testId={`${TEST}-source-amount`}
                    onChange={(value) => form.setData('source_amount', value)}
                />
                <Button type="submit" variant="danger" busy={form.processing} testId={`${TEST}-source-refund`}>
                    {t('admin.payment_request.source_refund', { gateway: source.gateway })}
                </Button>
            </form>
            {errors.source_amount && (
                <p className="mt-2 text-sm text-red-600 dark:text-red-400" data-testid={`${TEST}-source-error`}>
                    {errors.source_amount}
                </p>
            )}
            <ConfirmDialog
                open={asking}
                message={t('admin.payment_request.source_refund', { gateway: source.gateway })}
                confirmLabel={t('admin.payment_request.refund_submit')}
                cancelLabel={t('action.confirm_cancel')}
                busy={form.processing}
                testId={`${TEST}-source-confirm`}
                onConfirm={() =>
                    form.post(request.urls.sourceRefund, { preserveScroll: true, onFinish: () => setAsking(false) })
                }
                onCancel={() => setAsking(false)}
            />
        </li>
    );
}

/** Cancel a request that holds no money. */
function CancelRequest({ request }: { request: Detail }) {
    const t = useT();
    const [asking, setAsking] = useState(false);
    const form = useForm({});
    const errors = form.errors as Record<string, string | undefined>;
    if (request.locked || request.row.status === 'cancelled') {
        return null;
    }
    return (
        <div>
            <Button variant="danger" testId={`${TEST}-cancel`} onClick={() => setAsking(true)}>
                {t('admin.payment_request.cancel')}
            </Button>
            {errors.cancel && (
                <p className="mt-2 text-sm text-red-600 dark:text-red-400" data-testid={`${TEST}-cancel-error`}>
                    {errors.cancel}
                </p>
            )}
            <ConfirmDialog
                open={asking}
                message={t('admin.payment_request.cancel_confirm')}
                confirmLabel={t('admin.payment_request.cancel')}
                cancelLabel={t('action.confirm_cancel')}
                busy={form.processing}
                testId={`${TEST}-cancel-confirm`}
                onConfirm={() => form.post(request.urls.cancel, { onFinish: () => setAsking(false) })}
                onCancel={() => setAsking(false)}
            />
        </div>
    );
}
