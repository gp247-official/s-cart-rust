/**
 * Field rows of the shop settings: a field's on / off switch beside its "required" switch (`<key>_required`).
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-005
 * @aidlc-adr ADR-shop-admin-shop-config-hub-tabs
 */

/** A field of the form, as far as pairing needs it. */
type Keyed = { key: string };

/** One row: the switch of a field and its "required" switch, when it has one. */
export type FieldRow<T extends Keyed> = { field: T; required: T | null };

/** Rows of `fields` in declaration order: every `<key>_required` joins the row of `<key>`. */
export function fieldRows<T extends Keyed>(fields: T[]): FieldRow<T>[] {
    const byKey = new Map(fields.map((field) => [field.key, field]));
    return fields
        .filter((field) => !(field.key.endsWith('_required') && byKey.has(field.key.slice(0, -'_required'.length))))
        .map((field) => ({ field, required: byKey.get(`${field.key}_required`) ?? null }));
}

/** Whether a section is drawn as a table of field rows (`*_fields`). */
export function isFieldTable(sectionId: string): boolean {
    return sectionId.endsWith('_fields');
}
