/**
 * Money actions of an order (US-SADM-order-payment-ledger, US-SADM-order-payment-request-balance / -refund): record a
 * payment or a refund by hand, open a payment request for what is owed or to give money back. Allowed on a finalized
 * order too; the server checks the accounting period and that a refund does not exceed what was received.
 *
 * AI-DLC: unit shop-admin · story US-SADM-order-payment-ledger
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-order-payment-ledger
 * @aidlc-story US-shop-admin-order-next-steps
 * @aidlc-story US-SADM-order-payment-request-balance
 * @aidlc-story US-SADM-order-payment-request-refund
 * @aidlc-adr ADR-shop-admin-order-payment-ledger-seam
 */

import { Link } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Badge, Card } from '@gp247-core/components/Card';
import { FormField, Input } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { useReturnFocus } from '@gp247-core/lib/focus';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { requestTone } from './steps';
import { usePost } from './usePost';

const TEST = 'shop-admin-order';

/** Whether an amount shown as a raw decimal is above zero. */
export function positive(value: string | undefined): boolean {
    return Number(value ?? '0') > 0;
}

/** A payment request about the order. */
export type OrderRequest = { id: number; direction: 'in' | 'out'; amount: string; currency: string; status: string };

/** The payment requests of the order, newest first, each opening its own screen. */
export function RequestList({ requests, url }: { requests: OrderRequest[]; url: string }) {
    const t = useT();
    if (requests.length === 0) return null;
    return (
        <ul className="space-y-1" data-testid={`${TEST}-payment-request-list`}>
            {requests.map((request) => (
                <li key={request.id} data-testid="shop-admin-order-payment-request-item">
                    <Link href={`${url}/${request.id}`} className="text-brand-700 dark:text-brand-300 hover:underline">
                        #{request.id}
                    </Link>{' '}
                    {t(`admin.payment_request.direction_${request.direction}`)} · {request.amount} {request.currency}{' '}
                    <Badge tone={requestTone(request.status)}>
                        {t(`admin.payment_request.status_${request.status}`)}
                    </Badge>
                </li>
            ))}
        </ul>
    );
}

/** A payment or refund that was recorded. */
export type LedgerView = {
    kind: string;
    amount: string;
    method: string;
    reference: string;
    paidAt: string;
    note: string;
};

type FormProps = {
    base: string;
    /** Amount the form starts with. */
    start: string;
    received: string;
    errors: FieldErrors;
    onClose: () => void;
};

/** The form that records money by hand. */
function MoneyForm({ base, start, received, errors, onClose }: FormProps) {
    const t = useT();
    const [amount, setAmount] = useState(start);
    const [paidAt, setPaidAt] = useState('');
    const [method, setMethod] = useState('');
    const { busy, post } = usePost();
    const field = useRef<HTMLDivElement>(null);
    // WHY: the button that opened the form may be far up the page; the first field takes the keyboard and comes into view.
    useEffect(() => field.current?.querySelector('input')?.focus(), []);
    const refused = [errors.amount, errors.paid_at, errors.method, errors.note].filter(Boolean);
    const send = (kind: 'payment' | 'refund') =>
        post(`${base}/${kind}`, { amount, paid_at: paidAt, method }, { onSuccess: onClose });
    return (
        <div
            ref={field}
            className="space-y-3 rounded-md bg-gray-100 p-4 dark:bg-gray-900"
            data-testid={`${TEST}-money-form`}
        >
            {refused.map((message, index) => (
                <p
                    key={index}
                    className="text-sm text-red-600 dark:text-red-400"
                    role="alert"
                    data-testid={`${TEST}-money-error`}
                >
                    {message}
                </p>
            ))}
            <div className="grid gap-3 sm:grid-cols-3">
                <FormField
                    id="order-money-amount"
                    label={t('admin.order.payment_amount')}
                    testId={`${TEST}-money-amount`}
                >
                    <Input
                        id="order-money-amount"
                        inputMode="decimal"
                        value={amount}
                        onChange={setAmount}
                        testId={`${TEST}-money-amount`}
                    />
                </FormField>
                <FormField id="order-money-date" label={t('admin.order.payment_date')} testId={`${TEST}-money-date`}>
                    <Input
                        id="order-money-date"
                        type="date"
                        value={paidAt}
                        onChange={setPaidAt}
                        testId={`${TEST}-money-date`}
                    />
                </FormField>
                <FormField
                    id="order-money-method"
                    label={t('admin.order.payment_method_label')}
                    testId={`${TEST}-money-method`}
                >
                    <Input
                        id="order-money-method"
                        value={method}
                        onChange={setMethod}
                        testId={`${TEST}-money-method`}
                    />
                </FormField>
            </div>
            <div className="flex flex-wrap gap-2">
                <Button disabled={busy} onClick={() => send('payment')} testId={`${TEST}-record-payment`}>
                    {t('admin.order.record_payment_title')}
                </Button>
                {positive(received) ? (
                    <Button
                        variant="secondary"
                        disabled={busy}
                        onClick={() => send('refund')}
                        testId={`${TEST}-record-refund`}
                    >
                        {t('admin.order.record_refund_title')}
                    </Button>
                ) : null}
                <Button variant="ghost" disabled={busy} onClick={onClose} testId={`${TEST}-money-cancel`}>
                    {t('action.confirm_cancel')}
                </Button>
            </div>
        </div>
    );
}

type Props = {
    base: string;
    currency: string;
    received: { amount: string; value: string };
    balance: { amount: string; value: string };
    ledger: LedgerView[];
    requests: OrderRequest[];
    requestsUrl: string;
    canWrite: boolean;
    errors: FieldErrors;
    /** Whether the form that records money is open; the box at the top of the order opens it too. */
    recording: boolean;
    onRecording: (open: boolean) => void;
};

/** The payment card: received and owed, what was recorded, payment requests, and the form that records money. */
export function OrderMoney(props: Props) {
    const { base, currency, received, balance, ledger, requests, requestsUrl, canWrite, errors } = props;
    const { recording, onRecording } = props;
    const t = useT();
    const { busy, post } = usePost();
    const button = useReturnFocus(recording);
    const request = (kind: 'balance' | 'refund') => post(`${base}/payment_request`, { kind });
    return (
        <Card
            title={t('admin.order.payment_block')}
            testId={`${TEST}-money`}
            actions={
                canWrite && !recording ? (
                    <Button
                        ref={button}
                        variant="secondary"
                        size="sm"
                        onClick={() => onRecording(true)}
                        testId={`${TEST}-money-open`}
                    >
                        <Icon name="plus" className="size-4" />
                        {t('admin.order.record_money')}
                    </Button>
                ) : null
            }
        >
            <div className="space-y-4 text-sm">
                <dl className="grid grid-cols-2 gap-4 tabular-nums sm:max-w-md">
                    {(
                        [
                            ['received', received],
                            ['balance', balance],
                        ] as const
                    ).map(([code, row]) => (
                        <div key={code} data-testid={`${TEST}-total-${code}`}>
                            <dt className="text-gray-600 dark:text-gray-300">{t(`order.totals.${code}`)}</dt>
                            <dd className="text-lg font-bold">
                                {row.amount} {currency}
                            </dd>
                        </div>
                    ))}
                </dl>
                {canWrite && recording ? (
                    <MoneyForm
                        base={base}
                        // WHY empty once money came in: the same field records a refund, which nobody may do by one click.
                        start={positive(balance.value) && !positive(received.value) ? balance.value : ''}
                        received={received.value}
                        errors={errors}
                        onClose={() => onRecording(false)}
                    />
                ) : null}
                {ledger.length > 0 ? (
                    <ul
                        className="divide-y divide-gray-200 border-y border-gray-200 dark:divide-gray-700 dark:border-gray-700"
                        data-testid={`${TEST}-ledger`}
                    >
                        {ledger.map((entry, index) => (
                            <li key={index} className="flex flex-wrap justify-between gap-x-4 gap-y-0.5 py-2">
                                <span className="min-w-0 wrap-anywhere">
                                    <span className="font-semibold">
                                        {entry.kind === 'refund'
                                            ? t('admin.order.ledger_refund')
                                            : t('admin.order.ledger_payment')}
                                    </span>{' '}
                                    <span className="text-gray-600 dark:text-gray-300">
                                        {[entry.paidAt, entry.method, entry.reference, entry.note]
                                            .filter(Boolean)
                                            .join(' · ')}
                                    </span>
                                </span>
                                <span className="font-semibold tabular-nums">
                                    {entry.kind === 'refund' ? '−' : ''}
                                    {entry.amount}
                                </span>
                            </li>
                        ))}
                    </ul>
                ) : null}
                <RequestList requests={requests} url={requestsUrl} />
                {canWrite && (positive(balance.value) || positive(received.value)) ? (
                    <div className="flex flex-wrap gap-2" data-testid="shop-admin-order-payment-requests">
                        {positive(balance.value) ? (
                            <Button
                                variant="secondary"
                                size="sm"
                                disabled={busy}
                                onClick={() => request('balance')}
                                testId="shop-admin-order-create-balance-request"
                            >
                                <Icon name="link" className="size-4" />
                                {t('admin.order.payment_request_create_balance')}
                            </Button>
                        ) : null}
                        {positive(received.value) ? (
                            <Button
                                variant="ghost"
                                size="sm"
                                disabled={busy}
                                onClick={() => request('refund')}
                                testId="shop-admin-order-create-refund-request"
                            >
                                {t('admin.order.payment_request_create_refund')}
                            </Button>
                        ) : null}
                    </div>
                ) : null}
            </div>
        </Card>
    );
}
