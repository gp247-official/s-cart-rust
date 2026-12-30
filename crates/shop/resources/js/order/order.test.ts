import { describe, expect, it } from 'vitest';
import { decodeEntities, effectLabel, historyParts, statusName } from './history';
import { positive } from './MoneyActions';

describe('order history', () => {
    it('renders only <b> and decodes escaped values', () => {
        expect(historyParts("Change <b>phone</b> from '&lt;1&gt;' to 'a&#039;b'")).toEqual([
            { text: 'Change ', bold: false },
            { text: 'phone', bold: true },
            { text: " from '<1>' to 'a'b'", bold: false },
        ]);
        expect(historyParts('<script>x</script>')).toEqual([{ text: '<script>x</script>', bold: false }]);
        expect(decodeEntities('&amp;lt;')).toBe('&lt;');
    });

    it('names statuses or shows their id', () => {
        expect(statusName([[1, 'New']], 1)).toBe('New');
        expect(statusName([[1, 'New']], 9)).toBe('#9');
    });

    it('tells a placed order from a status change', () => {
        expect(effectLabel({ kind: 'placed', status: 'failed' })).toBe('admin.order.placed_failed');
        expect(effectLabel({ kind: 'placed', status: 'pending' })).toBe('admin.order.placed_pending');
        expect(effectLabel({ kind: 'status', status: 'failed' })).toBe('admin.order.effects_failed');
        expect(effectLabel({ kind: 'status', status: 'pending' })).toBe('admin.order.effects_pending');
    });
});

describe('money actions', () => {
    it('offers a request only for money above zero', () => {
        expect(positive('0')).toBe(false);
        expect(positive('0.01')).toBe(true);
        expect(positive(undefined)).toBe(false);
    });
});

import { EMPTY_LINE, lineFor, optionChoices, overStock, postedIndex, withOption, type PickedProduct } from './lines';

const shirt: PickedProduct = {
    id: 'PRD-1',
    sku: 'S1',
    name: 'Shirt',
    price: '30',
    stock: '2',
    buyOutOfStock: false,
    taxRate: '10',
    attributes: [
        {
            groupId: '7',
            groupName: 'Size',
            options: [
                { name: 'M', addPrice: '0' },
                { name: 'XL', addPrice: '2.5' },
            ],
        },
    ],
};

describe('order lines', () => {
    it('suggests the price of the first options and moves it by the difference', () => {
        const line = lineFor(shirt);
        expect(line.options).toEqual({ '7': 'M' });
        expect(line.price).toBe('30.00');
        expect(withOption(line, '7', 'XL').price).toBe('32.50');
        expect(withOption({ ...line, price: '40' }, '7', 'XL').price).toBe('42.50');
    });

    it('offers an empty choice until one is made and keeps a stored option the product lost', () => {
        const size = shirt.attributes[0]!;
        expect(optionChoices(size, undefined, 'Choose').map((c) => c.value)).toEqual(['', 'M', 'XL']);
        expect(optionChoices(size, 'XL', 'Choose').map((c) => c.value)).toEqual(['M', 'XL']);
        expect(optionChoices(size, 'S', 'Choose').map((c) => c.value)).toEqual(['S', 'M', 'XL']);
    });

    it('matches an error to its line when empty lines are not posted', () => {
        const lines = [EMPTY_LINE, lineFor(shirt), EMPTY_LINE, lineFor(shirt)];
        expect(lines.map((_, index) => postedIndex(lines, index))).toEqual([-1, 0, -1, 1]);
    });

    it('warns beyond the stock only when the shop refuses it', () => {
        expect(overStock('3', shirt)).toBe(true);
        expect(overStock('2', shirt)).toBe(false);
        expect(overStock('9', { ...shirt, buyOutOfStock: true })).toBe(false);
        expect(overStock('9', null)).toBe(false);
    });
});

import { contactFields, lineChange } from './EditBlocks';
import { methodOptions, type OrderFormInfo } from './OrderForm';
import { fromCustomer } from '../pages/order/OrderCreate';

const form: OrderFormInfo = {
    contact: [
        { name: 'first_name', required: true },
        { name: 'phone', required: false },
    ],
    paymentMethods: ['cash'],
    paymentRequired: false,
    shippingMethods: [],
    shippingRequired: false,
};

describe('order forms', () => {
    it('shows the contact fields the shop asks for and those the order has', () => {
        expect(contactFields(form, { first_name: 'Ann' })).toEqual(['first_name', 'phone']);
        expect(contactFields(form, { company: 'ACME' })).toEqual(['first_name', 'phone', 'company']);
    });

    it('posts the tax of a line only when it was typed', () => {
        const stored = {
            id: '1',
            name: 'Shirt',
            image: null,
            qty: '1',
            priceValue: '10',
            taxValue: '1',
            options: { '7': 'M' },
            groups: shirt.attributes,
        };
        expect(lineChange({ ...stored, qty: '2' }, stored)).toEqual({ detail_id: '1', qty: '2', price: '10' });
        expect(lineChange({ ...stored, taxValue: '3' }, stored)).toEqual({
            detail_id: '1',
            qty: '1',
            price: '10',
            tax: '3',
        });
        expect(lineChange({ ...stored, options: { '7': 'XL' } }, stored).options).toEqual({ '7': 'XL' });
    });

    it('keeps a stored method that no longer runs', () => {
        expect(methodOptions(['cash'], '').map((o) => o.value)).toEqual(['', 'cash']);
        expect(methodOptions(['cash'], 'old').map((o) => o.value)).toEqual(['', 'cash', 'old']);
    });

    it('splits a customer into contact and address, the country of the shop kept when they have none', () => {
        expect(
            fromCustomer({ first_name: 'Bea', last_name: null, city: 'Huế', country: null }, { country: 'VN' }),
        ).toEqual({
            contact: { first_name: 'Bea', last_name: '' },
            address: { city: 'Huế', country: 'VN' },
        });
    });
});
