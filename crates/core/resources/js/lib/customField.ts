/**
 * Custom fields in the admin client: the ordered choice list of a definition (`{"value": "label"}`) edited as rows,
 * and the values an entity form posts under `custom_fields`.
 *
 * @aidlc-unit admin-shell
 * @aidlc-story US-CMP-custom-field-hardening
 */

/** One row of the choice editor. */
export type ChoiceRow = { value: string; label: string };

/** Every JSON string token of a text, in order. */
const JSON_STRING = /"(?:[^"\\]|\\.)*"/g;

/**
 * The pairs of a flat JSON object of texts in the order they were written. `JSON.parse` alone moves keys that look
 * like whole numbers to the front, which would reorder a choice list such as `{"2": "Two", "1": "One"}`.
 */
function orderedPairs(stored: string, parsed: Record<string, unknown>): [string, unknown][] {
    const entries = Object.entries(parsed);
    if (entries.some(([, label]) => typeof label !== 'string')) {
        return entries;
    }
    const tokens = (stored.match(JSON_STRING) ?? []).map((token) => JSON.parse(token) as string);
    // WHY: an object repeating a key has more tokens than entries; the parsed object is then the safer reading.
    if (tokens.length !== entries.length * 2) {
        return entries;
    }
    return entries.map((_, index) => [tokens[index * 2], tokens[index * 2 + 1]]);
}

/** Rows of a stored choice list in typed order; unreadable text gives one empty row. */
export function choiceRows(stored: string | null | undefined): ChoiceRow[] {
    const rows: ChoiceRow[] = [];
    try {
        const parsed: unknown = JSON.parse(stored ?? '');
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
            for (const [value, label] of orderedPairs(stored ?? '', parsed as Record<string, unknown>)) {
                rows.push({ value, label: typeof label === 'string' ? label : '' });
            }
        }
    } catch {
        // WHY: a hand-edited or legacy value must still open in the editor rather than break the page.
    }
    return rows.length > 0 ? rows : [{ value: '', label: '' }];
}

/** The stored choice list of `rows` in their order: blank values dropped, the label defaulting to the value. */
export function serializeChoices(rows: ChoiceRow[]): string {
    const pairs = rows
        .map((row) => ({ value: row.value.trim(), label: row.label.trim() }))
        .filter((row) => row.value !== '')
        // WHY: written by hand, not from an object, so that values like "2" and "1" keep the typed order.
        .map((row) => `${JSON.stringify(row.value)}:${JSON.stringify(row.label === '' ? row.value : row.label)}`);
    return `{${pairs.join(',')}}`;
}

/** Value of a custom field as the form state holds it: a list for checkboxes, text otherwise. */
export type CustomFieldValue = string | string[];

/** Initial form state of `fields`: checkbox values split on commas. */
export function initialCustomValues(
    fields: { code: string; option: string; value: string }[],
): Record<string, CustomFieldValue> {
    return Object.fromEntries(
        fields.map((field) => [
            field.code,
            field.option === 'checkbox' ? field.value.split(',').filter((item) => item !== '') : field.value,
        ]),
    );
}

/** The posted shape of custom field values: single values under `custom_fields`, ticked lists under `custom_field_lists`. */
export function splitCustomValues(values: Record<string, CustomFieldValue>): {
    custom_fields: Record<string, string>;
    custom_field_lists: Record<string, string[]>;
} {
    const single: Record<string, string> = {};
    const lists: Record<string, string[]> = {};
    for (const [code, value] of Object.entries(values)) {
        if (Array.isArray(value)) {
            lists[code] = value;
        } else {
            single[code] = value;
        }
    }
    return { custom_fields: single, custom_field_lists: lists };
}
