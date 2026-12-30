/**
 * Pure rules of the address block: filtering choices, moving the highlight with the keyboard, and which values a
 * change clears (a parent change clears every level below it; a country change clears every mapped field).
 *
 * AI-DLC: unit shop-address · story US-shop-address-dependent-select
 * @aidlc-unit shop-address
 * @aidlc-story US-shop-address-dependent-select
 * @aidlc-adr ADR-shop-address-form-block-react-jinja
 */

import { matches } from './fold';
import type { AddressField, AddressOption, AddressSuggestion, AddressValues } from './types';

/** Choices whose name contains `query`, in their order. */
export function filterChoices(options: AddressOption[], query: string): AddressOption[] {
    return options.filter((option) => matches(option.name, query));
}

/** Next highlighted index after `key` among `count` choices (`-1` = none). */
export function moveHighlight(current: number, key: string, count: number): number {
    if (count === 0) {
        return -1;
    }
    if (key === 'ArrowDown') {
        return current + 1 >= count ? 0 : current + 1;
    }
    if (key === 'ArrowUp') {
        return current <= 0 ? count - 1 : current - 1;
    }
    return current;
}

/** Fields below `name` (children, grandchildren…) by `parent_field`. */
export function descendants(fields: AddressField[], name: string): string[] {
    const out: string[] = [];
    let frontier = [name];
    while (frontier.length > 0) {
        const fresh = fields
            .filter((f) => f.parent_field !== null && frontier.includes(f.parent_field))
            .map((f) => f.name)
            .filter((child) => !out.includes(child));
        out.push(...fresh);
        frontier = fresh;
    }
    return out;
}

/** `values` with `name` set to `option` (name and code) and every level below it cleared. */
export function choose(
    fields: AddressField[],
    values: AddressValues,
    name: string,
    option: AddressOption | null,
): AddressValues {
    const next: AddressValues = { ...values, [name]: option?.name ?? '', [`${name}_code`]: option?.code ?? '' };
    for (const child of descendants(fields, name)) {
        next[child] = '';
        next[`${child}_code`] = '';
    }
    return next;
}

/** `values` after the country changed: mapped fields are cleared, typed fields kept. */
export function changeCountry(fields: AddressField[], values: AddressValues, country: string): AddressValues {
    const next: AddressValues = { ...values, country };
    for (const field of fields.filter((f) => f.component !== null)) {
        next[field.name] = '';
        next[`${field.name}_code`] = '';
    }
    return next;
}

/** Whether a field fed by a list waits for its parent: the parent has neither a code nor a typed name. */
export function waitsForParent(field: AddressField, values: AddressValues): boolean {
    return (
        field.parent_field !== null &&
        (values[`${field.parent_field}_code`] ?? '') === '' &&
        (values[field.parent_field] ?? '').trim() === ''
    );
}

/**
 * Whether a list field must be typed because its parent was typed (a name without a code: the parent list fell
 * back to typing, or the address was saved without codes) — its list cannot be loaded without a parent code.
 */
export function parentTyped(field: AddressField, values: AddressValues): boolean {
    return (
        field.parent_field !== null &&
        (values[`${field.parent_field}_code`] ?? '') === '' &&
        (values[field.parent_field] ?? '').trim() !== ''
    );
}

/**
 * `values` filled from one postcode result: every field fed by a component of the result (not the postcode
 * itself), and every level below a filled field that the result does not fill is cleared.
 */
export function applySuggestion(
    fields: AddressField[],
    values: AddressValues,
    suggestion: AddressSuggestion,
): AddressValues {
    const next: AddressValues = { ...values };
    const filled: string[] = [];
    for (const field of fields) {
        const found = field.component ? suggestion.components[field.component] : undefined;
        if (found && field.input !== 'lookup') {
            next[field.name] = found.name;
            next[`${field.name}_code`] = found.code ?? '';
            filled.push(field.name);
        }
    }
    for (const name of filled) {
        for (const child of descendants(fields, name).filter((c) => !filled.includes(c))) {
            next[child] = '';
            next[`${child}_code`] = '';
        }
    }
    return next;
}

/** URL of an address endpoint with its parameters (empty ones left out). */
export function endpointUrl(base: string, path: string, params: Record<string, string>): string {
    const query = new URLSearchParams(Object.entries(params).filter(([, v]) => v !== '')).toString();
    return `${base}/${path}?${query}`;
}
