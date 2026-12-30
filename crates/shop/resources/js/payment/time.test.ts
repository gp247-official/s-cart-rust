/**
 * Times of the payment request screens round-trip between the browser time zone and UTC instants.
 *
 * @aidlc-unit payment-request
 */

import { describe, expect, it } from 'vitest';
import { fromLocalInput, shortTime, toLocalInput } from './time';

describe('payment request times', () => {
    it('a typed local time comes back unchanged after a round trip through UTC', () => {
        const typed = '2026-12-09T14:30';
        expect(toLocalInput(fromLocalInput(typed))).toBe(typed);
        expect(fromLocalInput(typed)).toMatch(/Z$/);
    });

    it('empty or invalid values stay empty', () => {
        expect(toLocalInput(null)).toBe('');
        expect(toLocalInput('not a date')).toBe('');
        expect(fromLocalInput('  ')).toBe('');
        expect(shortTime(null)).toBe('');
    });

    it('a stored instant shows as a short local date and time', () => {
        const local = new Date(2026, 11, 9, 8, 5);
        expect(shortTime(local.toISOString())).toBe('2026-12-09 08:05');
    });
});
