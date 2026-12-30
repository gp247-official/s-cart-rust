/**
 * Props shared by the list / panel screens of the front CMS (ADR-admin-shell-list-form-protocol): the page of
 * rows, the list state, headings, search texts, the open record and the stores a root administrator may file a
 * new record under.
 *
 * AI-DLC: unit front-admin · story US-FADM-006
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-006
 */

import { type SelectOption } from '@gp247-core/components/fields';
import { type ListState, type Paginated } from '@gp247-core/lib/list';

/** Props of a list / panel screen with rows `T` and open record `D`. */
export type ListScreenProps<T, D = T> = {
    rows: Paginated<T>;
    list: ListState;
    columns: { key: string; label: string; sortable: boolean }[];
    searchHint: string;
    noResult: string;
    editing: D | null;
    editMissing: boolean;
    stores: SelectOption[] | null;
};

/** `"1"` / `"0"` of a switch as the server stores it. */
export function switchValue(on: boolean): string {
    return on ? '1' : '0';
}

/** Drop-down options with a leading "none" choice. */
export function withNone(none: string, options: SelectOption[]): SelectOption[] {
    return [{ value: '', label: none }, ...options];
}
