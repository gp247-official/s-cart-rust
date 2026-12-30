/**
 * List half of the list/form protocol on the client (ADR-admin-shell-list-form-protocol): the list state lives in
 * the query string, so a list can be bookmarked, reloaded and shared, and every save brings the administrator back
 * to the same keyword, order, page and open record.
 *
 * AI-DLC: unit admin-shell · story US-UI-002
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-002
 * @aidlc-story US-LW-002
 * @aidlc-story US-AUI-two-panel-state-preservation
 * @aidlc-story US-admin-shell-list-search-trim
 * @aidlc-adr ADR-admin-shell-list-form-protocol
 */

import { router } from '@inertiajs/react';

/** Sort direction. */
export type SortDir = 'asc' | 'desc';

/** List state as the server resolved it (`list` prop of a list page). */
export type ListState = { q: string; sort: string; dir: SortDir; page: number; perPage: number };

/** A page of rows, as the framework paginator serializes it. */
export type Paginated<T> = {
    data: T[];
    current_page: number;
    last_page: number;
    per_page: number;
    total: number;
    from: number | null;
    to: number | null;
};

/** A page of rows whose total may still be counting (a simple paginator plus a deferred `total` prop). */
export type PagedRows<T> = Omit<Paginated<T>, 'total' | 'last_page'> & {
    total: number | null;
    last_page: number | null;
    next_page_url?: string | null;
};

/** Query string parameters of a list state, the open record included when given. */
export type ListQuery = Record<string, string>;

/** Characters trimmed from both ends of a keyword: every Unicode white space, as the server does. */
const OUTER_SPACE = /^[\s 　﻿]+|[\s 　﻿]+$/g;

/** The keyword without white space at both ends (spaces between words stay). */
export function trimKeyword(raw: string): string {
    return raw.replace(OUTER_SPACE, '');
}

/** Query string of `state`, plus the open record `edit` when given; an empty keyword is left out. */
export function listQuery(state: ListState, edit?: number | string | null): ListQuery {
    const query: ListQuery = {
        sort: state.sort,
        dir: state.dir,
        page: String(state.page),
        per_page: String(state.perPage),
    };
    const keyword = trimKeyword(state.q);
    if (keyword !== '') {
        query.q = keyword;
    }
    if (edit !== undefined && edit !== null) {
        query.edit = String(edit);
    }
    return query;
}

/** State after clicking the heading of `column`: the same column flips direction, another starts ascending. */
export function sortBy(state: ListState, column: string): ListState {
    const dir: SortDir = state.sort === column && state.dir === 'asc' ? 'desc' : 'asc';
    return { ...state, sort: column, dir, page: 1 };
}

/** State after searching `keyword` (trimmed), back on the first page. */
export function searchFor(state: ListState, keyword: string): ListState {
    return { ...state, q: trimKeyword(keyword), page: 1 };
}

/** State on page `page`, kept within the paginator's pages. */
export function onPage(state: ListState, page: number, lastPage: number): ListState {
    return { ...state, page: Math.min(Math.max(1, Math.trunc(page)), Math.max(1, lastPage)) };
}

/** List state as the forms post it back. */
export type PostedListState = { q: string; sort: string; dir: SortDir; page: number; per_page: number };

/** Body field the forms post back, so the server can redirect to the same list place. */
export function postedListState(state: ListState): PostedListState {
    return { q: trimKeyword(state.q), sort: state.sort, dir: state.dir, page: state.page, per_page: state.perPage };
}

/**
 * Navigation of a list page at `url`: each change visits the same page with the new query string, keeping the
 * scroll position and the component state (the edit panel stays open unless the change closes it).
 */
export function useListState(url: string, state: ListState, edit?: number | string | null) {
    const visit = (next: ListState, nextEdit: number | string | null | undefined = edit) => {
        router.get(url, listQuery(next, nextEdit), { preserveScroll: true, preserveState: true, replace: true });
    };
    return {
        state,
        search: (keyword: string) => visit(searchFor(state, keyword)),
        sort: (column: string) => visit(sortBy(state, column)),
        page: (page: number, lastPage: number) => visit(onPage(state, page, lastPage)),
        open: (id: number | string | null) => visit(state, id),
    };
}
