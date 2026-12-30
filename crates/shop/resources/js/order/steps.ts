/**
 * What an order still needs (US-shop-admin-order-next-steps): money to collect and goods to send, as long as the order is
 * not finished; and the color each status of an order stands for.
 *
 * AI-DLC: unit shop-admin · story US-shop-admin-order-next-steps
 * @aidlc-unit shop-admin
 * @aidlc-story US-shop-admin-order-next-steps
 */

import type { Tone } from '@gp247-core/components/Card';

/** Shipping status of an order whose goods have not left. */
export const NOT_SENT = 1;

/** Which of the two jobs are open. */
export type NextSteps = { collect: boolean; send: boolean };

/** The open jobs of an order; a finished order (`locked`) has none. */
export function nextSteps(order: { locked: boolean; balance: string; shippingStatus: number }): NextSteps {
    return {
        collect: !order.locked && Number(order.balance) > 0,
        send: !order.locked && order.shippingStatus === NOT_SENT,
    };
}

const ORDER: Record<number, Tone> = { 1: 'new', 2: 'todo', 3: 'todo', 4: 'bad', 5: 'done', 6: 'bad', 7: 'idle' };
const PAYMENT: Record<number, Tone> = { 1: 'todo', 2: 'todo', 3: 'done', 4: 'idle' };
const SHIPPING: Record<number, Tone> = { 1: 'idle', 2: 'new', 3: 'done', 4: 'idle' };

/** Color of an order status; a status the shop added itself is neutral. */
export function orderTone(status: number): Tone {
    return ORDER[status] ?? 'idle';
}

/** Color of a payment status. */
export function paymentTone(status: number): Tone {
    return PAYMENT[status] ?? 'idle';
}

/** Color of a shipping status. */
export function shippingTone(status: number): Tone {
    return SHIPPING[status] ?? 'idle';
}

const REQUEST: Record<string, Tone> = {
    open: 'new',
    partially_settled: 'todo',
    settled: 'done',
    cancelled: 'idle',
    expired: 'bad',
};

/** Color of the state of a payment request. */
export function requestTone(status: string): Tone {
    return REQUEST[status] ?? 'idle';
}

const SHIPMENT: Record<string, Tone> = {
    pending: 'todo',
    picked_up: 'new',
    in_transit: 'new',
    out_for_delivery: 'new',
    delivered: 'done',
    delivery_failed: 'bad',
    exception: 'bad',
    returning: 'todo',
    returned: 'idle',
    cancelled: 'idle',
};

/** Color of the state of a shipment. */
export function shipmentTone(status: string): Tone {
    return SHIPMENT[status] ?? 'idle';
}
