/**
 * One order (`shop::order/OrderDetail`, US-SADM-003): what it still needs (status, money to collect, goods to send), then
 * products with totals, payments, shipping, customer and history, each in one place and changed there; delete, and warnings
 * of side effects that failed after a status change (run again from here). A finalized order (canceled, done, refunded) is
 * read-only except its status and money.
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-story US-shop-admin-order-next-steps
 * @aidlc-story US-SADM-order-attribute-display
 * @aidlc-story US-SADM-order-attribute-slug
 * @aidlc-story US-SADM-order-currency-display
 * @aidlc-story US-SADM-order-finalized-lock
 * @aidlc-story US-SADM-order-audit-trail
 * @aidlc-story US-shop-admin-order-side-effects-durable
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { Button, buttonClass } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { Icon } from '@gp247-core/components/Icon';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { effectLabel, historyParts } from '../../order/history';
import type { PickedGroup } from '../../order/lines';
import { OrderMoney, type LedgerView, type OrderRequest } from '../../order/MoneyActions';
import type { AddressBlock } from '../../order/OrderAddress';
import { OrderCustomer } from '../../order/OrderCustomer';
import type { OrderFormInfo } from '../../order/OrderForm';
import { OrderProducts, type LineView, type TotalView } from '../../order/OrderProducts';
import { OrderSteps } from '../../order/OrderSteps';
import { OrderShipmentPanel, type OrderShipmentPanelProps } from '../../shipping/OrderShipmentPanel';
import { canBookShipment } from '../../shipping/types';

type HistoryView = { content: string; actor: string; at: string };
type EffectView = {
    id: number;
    kind: string;
    status: string;
    failedHooks: string;
    error: string | null;
    attempt: number;
    stale: boolean;
};
type Header = {
    id: string;
    storeId: string;
    firstName: string;
    lastName: string | null;
    email: string | null;
    phone: string | null;
    company: string | null;
    city: string | null;
    district: string | null;
    ward: string | null;
    address1: string | null;
    address2: string | null;
    address3: string | null;
    postcode: string | null;
    country: string | null;
    comment: string | null;
    paymentMethod: string | null;
    shippingMethod: string | null;
    currency: string;
    exchangeRate: string;
    status: number;
    paymentStatus: number;
    shippingStatus: number;
    channel: string | null;
    createdAt: string;
};

type OrderDetailProps = {
    detail: {
        order: Header;
        locked: boolean;
        lines: LineView[];
        totals: TotalView[];
        ledger: LedgerView[];
        history: HistoryView[];
    };
    form: OrderFormInfo;
    address: AddressBlock;
    optionGroups: Record<string, PickedGroup[]>;
    paymentRequests: OrderRequest[];
    effects: EffectView[];
    shipment: Omit<OrderShipmentPanelProps, 'base'>;
    statuses: [number, string][];
    paymentStatuses: [number, string][];
    shippingStatuses: [number, string][];
};

const TEST = 'shop-admin-order';

/** Address parts in S-Cart order (city, district, ward, lines), empty ones left out. */
export function addressOf(order: Header): string {
    return [order.city, order.district, order.ward, order.address1, order.address2, order.address3]
        .filter((part): part is string => !!part && part.trim() !== '')
        .join(', ');
}

/** Order detail page. */
export default function OrderDetailPage(props: OrderDetailProps) {
    const { detail, form, address, optionGroups, paymentRequests, effects, shipment: panel } = props;
    const t = useT();
    const { order, locked, lines, totals, ledger, history } = detail;
    const base = window.location.pathname.replace(/\/$/, '');
    const list = base.replace(/\/detail\/[^/]+$/, '');
    const mail = base.replace(/\/detail\//, '/mail/');
    const shipment = base.replace(/\/detail\//, '/shipment/');
    const canWrite = useCan('POST', `${base}/status`);
    const canMail = useCan('POST', mail);
    const canBook = useCan('POST', `${shipment}/create`) && canBookShipment(panel);
    const errors = (usePage().props.errors ?? {}) as FieldErrors;
    const [deleting, setDeleting] = useState(false);
    const [recording, setRecording] = useState(false);
    const [booking, setBooking] = useState(false);
    const post = (path: string, data: Record<string, number> = {}) =>
        router.post(`${base}/${path}`, data, { preserveScroll: true });
    const total = (code: string) => totals.find((row) => row.code === code) ?? { code, amount: '0', value: '0' };
    const balance = total('balance');

    return (
        <AdminLayout
            titleKey="order.order_detail"
            heading={<span data-testid={`${TEST}-id`}>#{order.id}</span>}
            summary={
                <p className="text-sm text-gray-600 dark:text-gray-300">
                    {[
                        order.createdAt,
                        order.currency,
                        Number(order.exchangeRate) === 1 ? '' : `× ${order.exchangeRate}`,
                    ]
                        .filter(Boolean)
                        .join(' · ')}
                </p>
            }
            back={{ href: list, label: t('admin.order.list'), testId: `${TEST}-back` }}
            actions={
                <>
                    <a
                        href={`${list}/invoice?order_id=${encodeURIComponent(order.id)}`}
                        className={buttonClass('secondary')}
                        data-testid={`${TEST}-invoice`}
                    >
                        <Icon name="printer" className="size-4" />
                        {t('order.invoice')}
                    </a>
                    {canMail && order.email ? (
                        <Button
                            variant="secondary"
                            onClick={() => router.post(mail, {}, { preserveScroll: true })}
                            testId={`${TEST}-resend-mail`}
                        >
                            <Icon name="mail" className="size-4" />
                            {t('order.send_mail')}
                        </Button>
                    ) : null}
                    {canWrite ? (
                        <Button variant="danger" onClick={() => setDeleting(true)} testId={`${TEST}-delete`}>
                            <Icon name="trash" className="size-4" />
                            {t('action.delete')}
                        </Button>
                    ) : null}
                </>
            }
        >
            <OrderNotices
                error={errors.order}
                locked={locked}
                effects={effects}
                canWrite={canWrite}
                onRetry={(id) => post(`effects/${id}/retry`)}
            />
            <OrderSteps
                order={order}
                locked={locked}
                balance={{ amount: `${balance.amount} ${order.currency}`, value: balance.value }}
                statuses={props.statuses}
                paymentStatuses={props.paymentStatuses}
                shippingStatuses={props.shippingStatuses}
                canWrite={canWrite}
                onStatus={(status) => post('status', { status })}
                onShippingStatus={(status) => post('shipping_status', { status })}
                onCollect={canWrite ? () => setRecording(true) : undefined}
                onSend={canBook ? () => setBooking(true) : undefined}
            />
            <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1fr)_21rem]">
                <div className="min-w-0 space-y-4">
                    <OrderProducts
                        base={base}
                        storeId={order.storeId}
                        currency={order.currency}
                        lines={lines}
                        totals={totals}
                        optionGroups={optionGroups}
                        errors={errors}
                        editable={!locked && canWrite}
                    />
                    <OrderMoney
                        base={base}
                        currency={order.currency}
                        received={total('received')}
                        balance={balance}
                        ledger={ledger}
                        requests={paymentRequests}
                        requestsUrl={list.replace(/\/order$/, '/payment_request')}
                        canWrite={canWrite}
                        errors={errors}
                        recording={recording}
                        onRecording={setRecording}
                    />
                    <div data-testid={`${TEST}-shipment`}>
                        <OrderShipmentPanel base={shipment} {...panel} booking={booking} onBooking={setBooking} />
                    </div>
                </div>
                <div className="min-w-0 space-y-4">
                    <OrderCustomer
                        base={base}
                        header={{
                            first_name: order.firstName,
                            last_name: order.lastName ?? '',
                            phone: order.phone ?? '',
                            company: order.company ?? '',
                            comment: order.comment ?? '',
                            payment_method: order.paymentMethod ?? '',
                            shipping_method: order.shippingMethod ?? '',
                        }}
                        email={form.contact.some((field) => field.name === 'email') ? order.email : null}
                        addressLine={[addressOf(order), order.postcode, order.country].filter(Boolean).join(' ')}
                        form={form}
                        address={address}
                        errors={errors}
                        editable={!locked && canWrite}
                    />
                    <OrderHistory history={history} />
                </div>
            </div>
            <ConfirmDialog
                open={deleting}
                message={t('action.delete_confirm')}
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={false}
                onConfirm={() => router.post(`${base}/delete`, {}, { onFinish: () => setDeleting(false) })}
                onCancel={() => setDeleting(false)}
                testId={`${TEST}-delete-dialog`}
            />
        </AdminLayout>
    );
}

type NoticesProps = {
    error?: string;
    locked: boolean;
    effects: EffectView[];
    canWrite: boolean;
    onRetry: (id: number) => void;
};

/** A refused action, the lock of a finished order, and the side effects that failed. */
function OrderNotices({ error, locked, effects, canWrite, onRetry }: NoticesProps) {
    const t = useT();
    const refused =
        'rounded-md border border-red-300 bg-red-50 p-3 text-sm text-red-800 dark:border-red-700 dark:bg-red-950 dark:text-red-200';
    return (
        <>
            {error ? (
                <p className={refused} role="alert" data-testid={`${TEST}-error`}>
                    {error}
                </p>
            ) : null}
            {locked ? (
                <p
                    className="rounded-md border border-gray-200 bg-white p-3 text-sm text-gray-700 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200"
                    data-testid="shop-admin-order-locked-notice"
                >
                    {t('admin.order.locked_no_edit')}
                </p>
            ) : null}
            {effects.map((effect) => (
                <div
                    key={effect.id}
                    className={`flex flex-wrap items-center justify-between gap-3 ${refused}`}
                    data-testid={`${TEST}-effect-${effect.status}`}
                >
                    <span>
                        {t(effectLabel(effect))}{' '}
                        {effect.error ? <span className="block text-xs">{effect.error}</span> : null}
                    </span>
                    {(effect.status === 'failed' || effect.stale) && canWrite ? (
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => onRetry(effect.id)}
                            testId={`${TEST}-effect-retry`}
                        >
                            {t('admin.order.effects_retry')}
                        </Button>
                    ) : null}
                </div>
            ))}
        </>
    );
}

/** What happened to the order, newest first, and who did it. */
function OrderHistory({ history }: { history: HistoryView[] }) {
    const t = useT();
    return (
        <Card title={t('admin.order.order_history')} testId={`${TEST}-history`}>
            {history.length === 0 ? (
                <EmptyState message={t('admin.no_records')} testId={`${TEST}-history-empty`} />
            ) : null}
            <ol className="text-sm">
                {history.map((line, index) => (
                    <li
                        key={index}
                        className="relative border-l border-gray-300 pb-4 pl-4 last:border-transparent last:pb-0 dark:border-gray-600"
                    >
                        <span
                            aria-hidden="true"
                            className="absolute top-1.5 -left-1 size-2 rounded-full bg-field dark:bg-gray-400"
                        />
                        <span className="block wrap-anywhere">
                            {historyParts(line.content).map((part, at) =>
                                part.bold ? <strong key={at}>{part.text}</strong> : <span key={at}>{part.text}</span>,
                            )}
                        </span>
                        <span className="text-xs text-gray-500 dark:text-gray-400">
                            {line.at} · {line.actor || t('admin.order.history_actor_system')}
                        </span>
                    </li>
                ))}
            </ol>
        </Card>
    );
}
