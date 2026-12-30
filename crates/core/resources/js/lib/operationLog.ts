/**
 * Operation log and failed sign-ins on the client: what a row says at a glance, and the query string of the filters.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-livewire-operation-log
 * @aidlc-story US-admin-shell-login-failure-list
 * @aidlc-adr ADR-admin-shell-operation-log-middleware
 */

/** How a write ended, as the server stores it. */
export type OperationResult = 'done' | 'invalid' | 'denied' | 'failed' | 'interrupted';

const RESULTS: readonly string[] = ['done', 'invalid', 'denied', 'failed', 'interrupted'];

/** Label key of a result; `null` for a row another program wrote, or a result this page does not know. */
export function resultLabel(result: string | null): string | null {
    return result !== null && RESULTS.includes(result) ? `admin.log.result.${result}` : null;
}

/** Badge colors of a result. */
export function resultColors(result: string | null): string {
    switch (result) {
        case 'done':
            return 'bg-green-100 text-green-800';
        case 'invalid':
        case 'interrupted':
            return 'bg-amber-100 text-amber-800';
        case 'denied':
        case 'failed':
            return 'bg-red-100 text-red-800';
        default:
            return 'bg-gray-100 text-gray-700';
    }
}

/** Whether there is anything to show of the submitted fields. */
export function hasFields(data: unknown): boolean {
    return typeof data === 'object' && data !== null && Object.keys(data).length > 0;
}

/** Filters of the failed sign-ins. */
export type FailureFilters = {
    audience: string | null;
    ip: string | null;
    identity: string | null;
    from: string | null;
    to: string | null;
};

/** Query string of `filters` on page `page`; what is not filled in is left out. */
export function failureQuery(filters: FailureFilters, page = 1): Record<string, string> {
    const query: Record<string, string> = {};
    for (const [name, value] of Object.entries(filters)) {
        const typed = value?.trim();
        if (typed) {
            query[name] = typed;
        }
    }
    if (page > 1) {
        query.page = String(page);
    }
    return query;
}
