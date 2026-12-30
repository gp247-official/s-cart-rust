/**
 * Unit tests of the marketplace screen's query string, pager and group choice.
 *
 * @aidlc-unit plugin-manager
 */

import { describe, expect, it } from 'vite-plus/test';
import { onlineQuery, pageNumbers, toggled, type OnlineFilters } from './online';

const filters: OnlineFilters = { keyword: '', free: false, compat: 'all', sort: 'download', groups: [] };

describe('onlineQuery', () => {
    it('leaves the defaults out', () => {
        expect(onlineQuery('plugin', filters)).toEqual({ type: 'plugin' });
    });

    it('keeps every filter when the page changes', () => {
        const all: OnlineFilters = {
            keyword: ' pay ',
            free: true,
            compat: 'compatible',
            sort: 'rating',
            groups: ['Payment', 'Other'],
        };
        expect(onlineQuery('plugin', all, 3)).toEqual({
            type: 'plugin',
            keyword: 'pay',
            free: '1',
            compat: 'compatible',
            sort: 'rating',
            groups: 'Payment,Other',
            page: '3',
        });
        expect(onlineQuery('template', all).groups).toBeUndefined();
    });
});

describe('pageNumbers', () => {
    it('shows nothing for one page', () => {
        expect(pageNumbers(1, 1)).toEqual([]);
    });

    it('shows the first, the last and the pages around the current one', () => {
        expect(pageNumbers(1, 3)).toEqual([1, 2, 3]);
        expect(pageNumbers(6, 12)).toEqual([1, null, 4, 5, 6, 7, 8, null, 12]);
        expect(pageNumbers(12, 12)).toEqual([1, null, 10, 11, 12]);
    });
});

describe('toggled', () => {
    it('adds and removes a group', () => {
        expect(toggled(['Payment'], 'Other')).toEqual(['Payment', 'Other']);
        expect(toggled(['Payment', 'Other'], 'Payment')).toEqual(['Other']);
    });
});
