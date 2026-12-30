/**
 * Pieces shared by the create and edit forms of an order: what the shop asks for (contact fields, payment and shipping
 * methods) and the select of a method.
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { FormField, Select } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';
import { fieldLabel } from './history';

/** What the shop asks for on an order. */
export type OrderFormInfo = {
    contact: { name: string; required: boolean }[];
    paymentMethods: string[];
    paymentRequired: boolean;
    shippingMethods: string[];
    shippingRequired: boolean;
};

/** Choices of a method: none, the running ones, and the stored one when it no longer runs. */
export function methodOptions(methods: string[], stored: string): { value: string; label: string }[] {
    const known = stored === '' || methods.includes(stored) ? methods : [...methods, stored];
    return [{ value: '', label: '—' }, ...known.map((method) => ({ value: method, label: method }))];
}

type MethodProps = {
    name: 'payment_method' | 'shipping_method';
    methods: string[];
    /** Method saved on the order (kept in the list). */
    stored: string;
    value: string;
    required?: boolean;
    error?: string;
    onChange: (value: string) => void;
    testId: string;
};

/** Select of the payment or shipping method. */
export function MethodField({ name, methods, stored, value, required, error, onChange, testId }: MethodProps) {
    const t = useT();
    return (
        <FormField
            id={`order-${name}`}
            label={`${t(fieldLabel(name))}${required ? ' *' : ''}`}
            error={error}
            testId={testId}
        >
            <Select
                id={`order-${name}`}
                value={value}
                options={methodOptions(methods, stored)}
                invalid={!!error}
                onChange={onChange}
                testId={`${testId}-select`}
            />
        </FormField>
    );
}
