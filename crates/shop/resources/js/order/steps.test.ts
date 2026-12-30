import { describe, expect, it } from 'vite-plus/test';

import { nextSteps, orderTone, paymentTone, requestTone, shipmentTone, shippingTone } from './steps';

describe('what an order still needs', () => {
    it('is the money still owed and the goods not sent', () => {
        expect(nextSteps({ locked: false, balance: '40', shippingStatus: 1 })).toEqual({ collect: true, send: true });
        expect(nextSteps({ locked: false, balance: '0', shippingStatus: 1 })).toEqual({ collect: false, send: true });
        expect(nextSteps({ locked: false, balance: '0.01', shippingStatus: 2 })).toEqual({
            collect: true,
            send: false,
        });
    });

    it('is nothing when the customer paid too much', () => {
        expect(nextSteps({ locked: false, balance: '-5', shippingStatus: 3 })).toEqual({ collect: false, send: false });
    });

    it('is nothing once the order is finished', () => {
        expect(nextSteps({ locked: true, balance: '40', shippingStatus: 1 })).toEqual({ collect: false, send: false });
    });
});

describe('the color of a status', () => {
    it('says how far the order is', () => {
        expect([1, 2, 4, 5].map(orderTone)).toEqual(['new', 'todo', 'bad', 'done']);
        expect([1, 3].map(paymentTone)).toEqual(['todo', 'done']);
        expect([1, 2, 3].map(shippingTone)).toEqual(['idle', 'new', 'done']);
    });

    it('is neutral for a status the shop added', () => {
        expect([orderTone(99), paymentTone(99), shippingTone(99)]).toEqual(['idle', 'idle', 'idle']);
    });
});

describe('the color of a payment request and of a shipment', () => {
    it('tells what is under way, finished or wrong', () => {
        expect(['open', 'partially_settled', 'settled', 'expired', 'cancelled'].map(requestTone)).toEqual([
            'new',
            'todo',
            'done',
            'bad',
            'idle',
        ]);
        expect(['pending', 'in_transit', 'delivered', 'delivery_failed', 'returned'].map(shipmentTone)).toEqual([
            'todo',
            'new',
            'done',
            'bad',
            'idle',
        ]);
        expect([requestTone('?'), shipmentTone('?')]).toEqual(['idle', 'idle']);
    });
});
