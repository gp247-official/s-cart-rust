import { describe, expect, it } from 'vitest';
import { addressErrors, addressLine, fullName } from './form';

describe('customer form helpers', () => {
    it('hands the address block its own errors by field', () => {
        const errors = addressErrors({ 'address.city': 'Required', email: 'Taken', 'address.address1': 'Too long' });
        expect(errors).toEqual({ city: 'Required', address1: 'Too long' });
    });

    it('names a customer without stray spaces', () => {
        expect(fullName('Lan', null)).toBe('Lan');
        expect(fullName('Lan', 'Nguyen')).toBe('Lan Nguyen');
    });

    it('joins the filled parts of an address', () => {
        expect(addressLine(['12 Hang Bai', '', null, 'Ha Noi'])).toBe('12 Hang Bai, Ha Noi');
        expect(addressLine([null, ' '])).toBe('');
    });
});
