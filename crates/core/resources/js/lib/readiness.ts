/**
 * Conditions a configuration form or a feature still needs, as the server sends them.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-config-form-readiness
 */

/** Outcome of a condition. */
export type ReadinessState = 'ok' | 'warning' | 'error';

/** One condition, translated by the server. */
export type ReadinessItem = {
    key: string;
    state: ReadinessState;
    message: string;
    fix_url: string | null;
    fix_label: string | null;
};

/** The most pressing outcome among `items`; `ok` when nothing is missing. */
export function overallState(items: ReadinessItem[]): ReadinessState {
    if (items.some(({ state }) => state === 'error')) {
        return 'error';
    }
    return items.some(({ state }) => state === 'warning') ? 'warning' : 'ok';
}

/** `items` parted into what is missing and what is in place, each in the order given. */
export function parted(items: ReadinessItem[]): { missing: ReadinessItem[]; met: ReadinessItem[] } {
    return {
        missing: items.filter(({ state }) => state !== 'ok'),
        met: items.filter(({ state }) => state === 'ok'),
    };
}
