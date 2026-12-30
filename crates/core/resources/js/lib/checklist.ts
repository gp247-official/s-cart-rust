/**
 * Checklist settings (`FieldKind::Checklist`): the server stores the chosen values as a JSON list, the page edits
 * them as a set of checkboxes.
 *
 * @aidlc-unit admin-shell
 * @aidlc-story US-SADM-shop-config-scope-levels
 */

/** Chosen values of a stored checklist; anything that is not a JSON list of strings reads as nothing chosen. */
export function parseChecklist(stored: string): string[] {
    try {
        const parsed: unknown = JSON.parse(stored);
        return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === 'string') : [];
    } catch {
        return [];
    }
}

/** The stored form of `chosen`, in the order of `options` and each value once. */
export function serializeChecklist(options: { value: string }[], chosen: string[]): string {
    return JSON.stringify(options.map((option) => option.value).filter((value) => chosen.includes(value)));
}

/** `chosen` with `value` added when absent, removed when present. */
export function toggleChoice(chosen: string[], value: string): string[] {
    return chosen.includes(value) ? chosen.filter((item) => item !== value) : [...chosen, value];
}
