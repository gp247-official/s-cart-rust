import { describe, expect, it } from 'vitest';
import { canSubmitRebase, suggestedRate } from './rebase';

const targets = [
    { code: 'VND', name: 'Dong', suggestedRate: '0.00005' },
    { code: 'XAU', name: 'Gold', suggestedRate: null },
];

describe('base change dialog', () => {
    it('prefills the suggested rate of the chosen currency', () => {
        expect(suggestedRate(targets, 'VND')).toBe('0.00005');
        expect(suggestedRate(targets, 'XAU')).toBe('');
        expect(suggestedRate(targets, 'EUR')).toBe('');
    });

    it('needs a target, a real rate and the confirmation', () => {
        expect(canSubmitRebase('VND', '0.00005', true)).toBe(true);
        expect(canSubmitRebase('VND', '0.00005', false)).toBe(false);
        expect(canSubmitRebase('', '0.5', true)).toBe(false);
        expect(canSubmitRebase('VND', '1', true)).toBe(false);
        expect(canSubmitRebase('VND', '0', true)).toBe(false);
        expect(canSubmitRebase('VND', 'abc', true)).toBe(false);
    });
});
