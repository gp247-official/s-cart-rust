/**
 * Base change of the currency screen: what the dialog may submit (US-SADM-currency-rebase-ui).
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-currency-rebase-ui
 * @aidlc-adr ADR-shop-admin-currency-base-invariant
 */

/** A currency that may become the base, with the rate suggested for the outgoing base. */
export type RebaseTarget = { code: string; name: string; suggestedRate: string | null };

/** Rate shown when `code` is picked: the server's suggestion, blank when it has none. */
export function suggestedRate(targets: RebaseTarget[], code: string): string {
    return targets.find((target) => target.code === code)?.suggestedRate ?? '';
}

/** Whether the dialog may be submitted: a target, a rate above 0 other than 1, and the confirmation. */
export function canSubmitRebase(target: string, rate: string, confirmed: boolean): boolean {
    const value = Number(rate);
    return target !== '' && rate.trim() !== '' && Number.isFinite(value) && value > 0 && value !== 1 && confirmed;
}
