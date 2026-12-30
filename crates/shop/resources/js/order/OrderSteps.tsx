/**
 * The three boxes at the top of an order (US-shop-admin-order-next-steps): its status, the money still to collect and the
 * goods to send. A box with an open job stands out and has the button that does it. The statuses save as soon as they change.
 *
 * AI-DLC: unit shop-admin · story US-shop-admin-order-next-steps
 * @aidlc-unit shop-admin
 * @aidlc-story US-shop-admin-order-next-steps
 * @aidlc-story US-SADM-003
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import type { ReactNode } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Badge } from '@gp247-core/components/Card';
import { CONTROL } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { useT } from '@gp247-core/lib/i18n';
import { statusName } from './history';
import { nextSteps, paymentTone } from './steps';

const TEST = 'shop-admin-order';

type Statuses = [number, string][];

type Props = {
    order: { status: number; paymentStatus: number; shippingStatus: number };
    locked: boolean;
    /** Money still owed, as shown and as a number. */
    balance: { amount: string; value: string };
    statuses: Statuses;
    paymentStatuses: Statuses;
    shippingStatuses: Statuses;
    canWrite: boolean;
    onStatus: (status: number) => void;
    onShippingStatus: (status: number) => void;
    /** Opens the form that records money; left out for somebody who may not. */
    onCollect?: () => void;
    /** Opens the form that books a carrier; left out when no carrier can be booked. */
    onSend?: () => void;
};

/** One box; an open job gives it the color of something to do. */
function Step({ open, testId, children }: { open: boolean; testId: string; children: ReactNode }) {
    return (
        <div
            className={`flex flex-col gap-3 rounded-lg border p-4 ${
                open
                    ? 'border-amber-400 bg-amber-50 dark:border-amber-600 dark:bg-amber-950/40'
                    : 'border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800'
            }`}
            data-testid={testId}
            data-open={open}
        >
            {children}
        </div>
    );
}

/** Name of a box and its icon. */
function StepTitle({ icon, children }: { icon: string; children: ReactNode }) {
    return (
        <span className="flex items-center gap-2 text-sm font-semibold text-gray-600 dark:text-gray-300">
            <Icon name={icon} />
            {children}
        </span>
    );
}

type StatusProps = {
    id: string;
    icon: string;
    label: string;
    value: number;
    choices: Statuses;
    disabled: boolean;
    onChange: (status: number) => void;
    testId: string;
};

/** A labelled status that saves when it changes. */
function StatusSelect({ id, icon, label, value, choices, disabled, onChange, testId }: StatusProps) {
    const known = choices.some(([status]) => status === value);
    return (
        <label htmlFor={id} className="space-y-3">
            <StepTitle icon={icon}>{label}</StepTitle>
            <select
                id={id}
                value={String(value)}
                disabled={disabled}
                onChange={(event) => onChange(Number(event.target.value))}
                className={`${CONTROL} mt-3 text-base font-semibold`}
                data-testid={testId}
            >
                {known ? null : <option value={String(value)}>{statusName(choices, value)}</option>}
                {choices.map(([status, name]) => (
                    <option key={status} value={String(status)}>
                        {name}
                    </option>
                ))}
            </select>
        </label>
    );
}

/** The three boxes. */
export function OrderSteps(props: Props) {
    const { order, locked, balance, statuses, paymentStatuses, shippingStatuses, canWrite } = props;
    const { onStatus, onShippingStatus, onCollect, onSend } = props;
    const t = useT();
    const open = nextSteps({ locked, balance: balance.value, shippingStatus: order.shippingStatus });
    return (
        <div className="grid gap-4 md:grid-cols-3" data-testid={`${TEST}-statuses`}>
            <Step open={false} testId={`${TEST}-step-status`}>
                <StatusSelect
                    id="order-status"
                    icon="receipt"
                    label={t('order.order_status')}
                    value={order.status}
                    choices={statuses}
                    disabled={!canWrite}
                    onChange={onStatus}
                    testId={`${TEST}-status`}
                />
            </Step>
            <Step open={open.collect} testId={`${TEST}-step-collect`}>
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <StepTitle icon="coins">{t('admin.order.to_collect')}</StepTitle>
                    <Badge tone={paymentTone(order.paymentStatus)} testId="shop-admin-order-payment-status-badge">
                        {statusName(paymentStatuses, order.paymentStatus)}
                    </Badge>
                </div>
                <p className="text-2xl font-bold tabular-nums" data-testid={`${TEST}-step-balance`}>
                    {balance.amount}
                </p>
                {open.collect && onCollect ? (
                    <Button onClick={onCollect} className="mt-auto" testId={`${TEST}-step-collect-open`}>
                        {t('admin.order.collect_now')}
                    </Button>
                ) : null}
            </Step>
            <Step open={open.send} testId={`${TEST}-step-send`}>
                <StatusSelect
                    id="order-shipping-status"
                    icon="truck"
                    label={t('admin.shipment.title')}
                    value={order.shippingStatus}
                    choices={shippingStatuses}
                    disabled={!canWrite}
                    onChange={onShippingStatus}
                    testId={`${TEST}-shipping-status`}
                />
                {open.send && onSend ? (
                    <Button
                        variant={open.collect && onCollect ? 'secondary' : 'primary'}
                        onClick={onSend}
                        className="mt-auto"
                        testId={`${TEST}-step-send-open`}
                    >
                        {t('admin.shipment.create')}
                    </Button>
                ) : null}
            </Step>
        </div>
    );
}
