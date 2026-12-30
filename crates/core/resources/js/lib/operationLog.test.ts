import { describe, expect, it } from 'vite-plus/test';

import { failureQuery, hasFields, resultColors, resultLabel } from './operationLog';

describe('result of a row', () => {
    it('names the known results and nothing else', () => {
        expect(resultLabel('denied')).toBe('admin.log.result.denied');
        expect(resultLabel('LIVEWIRE')).toBeNull();
        expect(resultLabel(null)).toBeNull();
    });

    it('colors what went wrong differently from what was done', () => {
        const [done, invalid, denied, unknown] = ['done', 'invalid', 'denied', null].map(resultColors);
        expect(new Set([done, invalid, denied, unknown]).size).toBe(4);
        expect(resultColors('failed')).toBe(denied);
    });
});

describe('submitted fields', () => {
    it('are worth opening only when there is one', () => {
        expect(hasFields({ key: 'a' })).toBe(true);
        expect([null, undefined, {}, 'text'].some(hasFields)).toBe(false);
    });
});

describe('failureQuery', () => {
    const none = { audience: null, ip: null, identity: null, from: null, to: null };

    it('leaves out what is not filled in and the first page', () => {
        expect(failureQuery(none)).toEqual({});
        expect(failureQuery({ ...none, ip: ' 198.51 ', identity: '   ' }, 1)).toEqual({ ip: '198.51' });
        expect(failureQuery({ ...none, from: '2026-12-01' }, 3)).toEqual({ from: '2026-12-01', page: '3' });
    });
});
