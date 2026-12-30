/**
 * Pure helpers of the shipping screens.
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
 * @aidlc-unit shop-shipping
 */

import { describe, expect, it } from 'vitest';
import { blockToOrigin, canBookShipment, capabilityKeys, isActive, originToBlock, type ShipmentView } from './types';

describe('pick-up address and the address block', () => {
    it('maps the settings to the block fields and back with the codes', () => {
        const values = {
            shipping_origin_province: 'Hà Nội',
            shipping_origin_ward: 'Ba Đình',
            shipping_origin_address: '1 Lê Lợi',
        };
        const block = originToBlock(values, { country: 'VN', city_code: '01' });
        expect(block).toMatchObject({ city: 'Hà Nội', ward: 'Ba Đình', address1: '1 Lê Lợi', city_code: '01' });
        const back = blockToOrigin(values, { ...block, ward: 'Phường Ba Đình', ward_code: '00004' });
        expect(back).toMatchObject({ shipping_origin_ward: 'Phường Ba Đình', ward_code: '00004', city_code: '01' });
        expect(back).not.toHaveProperty('address1_code');
    });
});

describe('carriers and shipments', () => {
    it('lists quoting first, then what the carrier can do', () => {
        const keys = capabilityKeys({
            shipments: true,
            cancel: false,
            documents: true,
            tracking: false,
            webhook: false,
            cod: true,
        });
        expect(keys).toEqual([
            'admin.shipping.cap_rates',
            'admin.shipping.cap_shipments',
            'admin.shipping.cap_documents',
            'admin.shipping.cap_cod',
        ]);
    });

    it('a cancelled shipment no longer counts', () => {
        const base = { status: 'pending' } as ShipmentView;
        expect(isActive(base)).toBe(true);
        expect(isActive({ ...base, status: 'cancelled' })).toBe(false);
    });
});

describe('booking a shipment', () => {
    const carrier = (shipments: boolean) => ({ id: 'Carrier', capabilities: { shipments }, fields: [] }) as never;
    const under = { status: 'created' } as ShipmentView;

    it('needs an open order, a carrier that takes bookings and no shipment under way', () => {
        const panel = { order: { locked: false }, shipments: [], carriers: [carrier(true)] };
        expect(canBookShipment(panel)).toBe(true);
        expect(canBookShipment({ ...panel, order: { locked: true } })).toBe(false);
        expect(canBookShipment({ ...panel, carriers: [carrier(false)] })).toBe(false);
        expect(canBookShipment({ ...panel, shipments: [under] })).toBe(!isActive(under));
        expect(isActive(under)).toBe(true);
    });
});
