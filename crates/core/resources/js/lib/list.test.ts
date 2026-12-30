import { describe, expect, it } from 'vite-plus/test';

import { listQuery, onPage, postedListState, searchFor, sortBy, trimKeyword, type ListState } from './list';

const state: ListState = { q: '', sort: 'key', dir: 'asc', page: 3, perPage: 20 };

describe('trimKeyword', () => {
    it('drops every white space at both ends and keeps spaces between words', () => {
        expect(trimKeyword(' \t　sample product \n')).toBe('sample product');
        expect(trimKeyword('　  ')).toBe('');
    });
});

describe('listQuery', () => {
    it('carries order, page, size and the open record, leaving out an empty keyword', () => {
        expect(listQuery(state, 7)).toEqual({ sort: 'key', dir: 'asc', page: '3', per_page: '20', edit: '7' });
        expect(listQuery({ ...state, q: '  fan ' })).toMatchObject({ q: 'fan' });
        expect(listQuery(state, null)).not.toHaveProperty('edit');
    });
});

describe('list changes', () => {
    it('flips the direction on the same column and starts ascending on another, back on page one', () => {
        expect(sortBy(state, 'key')).toMatchObject({ sort: 'key', dir: 'desc', page: 1 });
        expect(sortBy({ ...state, dir: 'desc' }, 'key')).toMatchObject({ dir: 'asc' });
        expect(sortBy(state, 'value')).toMatchObject({ sort: 'value', dir: 'asc', page: 1 });
    });

    it('searches the trimmed keyword from the first page', () => {
        expect(searchFor(state, ' phone ')).toMatchObject({ q: 'phone', page: 1 });
    });

    it('keeps the page within the pages of the list', () => {
        expect(onPage(state, 0, 4).page).toBe(1);
        expect(onPage(state, 9, 4).page).toBe(4);
        expect(onPage(state, 2.7, 4).page).toBe(2);
        expect(onPage(state, 5, 0).page).toBe(1);
    });

    it('posts back the state a save returns to', () => {
        expect(postedListState({ ...state, q: ' x ' })).toEqual({
            q: 'x',
            sort: 'key',
            dir: 'asc',
            page: 3,
            per_page: 20,
        });
    });
});
