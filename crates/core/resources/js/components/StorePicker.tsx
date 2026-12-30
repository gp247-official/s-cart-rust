/**
 * Store of a record (ADR-admin-shell-admin-store-scope): a root administrator of a multi-store site picks the store a
 * new record belongs to; everyone else never sees it (the server binds their own store).
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-store-scope-ui-root-only
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-store-scope-ui-root-only
 * @aidlc-story US-admin-shell-store-scoped-resource
 * @aidlc-adr ADR-admin-shell-admin-store-scope
 */

import { usePage } from '@inertiajs/react';
import { FormField, Select, type SelectOption } from './fields';
import { storePickerVisible, type AdminSharedProps } from '../lib/types';

type StorePickerProps = {
    label: string;
    stores: SelectOption[];
    value: string;
    error?: string;
    onChange: (store: string) => void;
    testId: string;
};

/** Store select, shown only to a root administrator when several stores run. */
export function StorePicker({ label, stores, value, error, onChange, testId }: StorePickerProps) {
    const { store } = usePage<AdminSharedProps>().props;
    if (!storePickerVisible(store)) {
        return null;
    }
    return (
        <FormField id="store-picker" label={label} error={error} testId={testId}>
            <Select
                id="store-picker"
                value={value}
                options={stores}
                invalid={Boolean(error)}
                onChange={onChange}
                testId={testId}
            />
        </FormField>
    );
}
