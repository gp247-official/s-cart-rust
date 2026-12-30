/**
 * What the marketplace screen computes without React: its query string, the pager and the choice of groups.
 *
 * AI-DLC: unit plugin-manager · story US-PLG-002
 * @aidlc-unit plugin-manager
 * @aidlc-story US-PLG-002
 * @aidlc-story US-PLG-config-code-filter
 */

/** Filters of the screen. */
export type OnlineFilters = {
    keyword: string;
    free: boolean;
    compat: 'all' | 'compatible';
    sort: string;
    groups: string[];
};

/** Pages shown on each side of the current one. */
const WINDOW = 2;

/**
 * Query parameters of the screen for `filters` on `page`: every filter in use is kept, defaults are left out.
 */
export function onlineQuery(type: string, filters: OnlineFilters, page = 1): Record<string, string> {
    const query: Record<string, string> = { type };
    if (filters.keyword.trim() !== '') {
        query.keyword = filters.keyword.trim();
    }
    if (filters.free) {
        query.free = '1';
    }
    if (filters.compat === 'compatible') {
        query.compat = 'compatible';
    }
    if (filters.sort !== '' && filters.sort !== 'download') {
        query.sort = filters.sort;
    }
    if (type === 'plugin' && filters.groups.length > 0) {
        query.groups = filters.groups.join(',');
    }
    if (page > 1) {
        query.page = String(page);
    }
    return query;
}

/**
 * Page numbers of the pager: the first, the last and those around the current one; `null` stands for a gap.
 * Empty for a single page.
 */
export function pageNumbers(current: number, last: number): (number | null)[] {
    if (last <= 1) {
        return [];
    }
    const shown = [...new Set([1, last, ...Array.from({ length: 2 * WINDOW + 1 }, (_, i) => current - WINDOW + i)])]
        .filter((page) => page >= 1 && page <= last)
        .sort((a, b) => a - b);
    return shown.flatMap((page, index) => {
        const previous = shown[index - 1];
        return previous !== undefined && page > previous + 1 ? [null, page] : [page];
    });
}

/** `groups` with `group` added, or removed when it is there. */
export function toggled(groups: string[], group: string): string[] {
    return groups.includes(group) ? groups.filter((other) => other !== group) : [...groups, group];
}
