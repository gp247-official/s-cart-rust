/**
 * Customer of a new order: searched by name, email or phone in the store of the order; the chosen one fills the contact
 * and address fields. Without one the order is a guest's.
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Input } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';

type Found = { id: string; name: string; email: string | null };
type Customer = { id: string; name: string };
/** Contact and address of a customer. */
export type CustomerInfo = Record<string, string | null>;

type Props = {
    /** Base URL of the orders (`/gp247_admin/order`). */
    base: string;
    store: string;
    chosen: Customer | null;
    onPick: (customer: Customer | null, info: CustomerInfo) => void;
    testId: string;
};

/** Fetches JSON; any failure reads as `null`. */
async function getJson<T>(url: string): Promise<T | null> {
    try {
        const response = await fetch(url, { headers: { Accept: 'application/json' }, credentials: 'same-origin' });
        return response.ok ? ((await response.json()) as T) : null;
    } catch {
        return null;
    }
}

/** The customer picker. */
export function CustomerPicker({ base, store, chosen, onPick, testId }: Props) {
    const t = useT();
    const [term, setTerm] = useState('');
    const [found, setFound] = useState<Found[] | null>(null);
    const search = async () => {
        const query = new URLSearchParams({ term, store_id: store }).toString();
        setFound((await getJson<Found[]>(`${base}/customer_search?${query}`)) ?? []);
    };
    const pick = async (customer: Found) => {
        const info = await getJson<CustomerInfo>(`${base}/user_info?id=${encodeURIComponent(customer.id)}`);
        setFound(null);
        if (info) onPick({ id: customer.id, name: customer.name }, info);
    };
    return (
        <div className="space-y-2" data-testid={testId}>
            <p className="text-sm">
                <span className="font-medium" data-testid={`${testId}-chosen`}>
                    {chosen?.name ?? t('admin.order.no_customer')}
                </span>
                {chosen ? (
                    <Button variant="ghost" onClick={() => onPick(null, {})} testId={`${testId}-clear`}>
                        {t('admin.order.guest')}
                    </Button>
                ) : null}
            </p>
            <div className="flex gap-2">
                <Input
                    id="order-customer-search"
                    value={term}
                    placeholder={t('admin.order.select_customer')}
                    aria-label={t('admin.order.select_customer')}
                    onChange={setTerm}
                    testId={`${testId}-search`}
                />
                <Button variant="secondary" onClick={() => void search()} testId={`${testId}-find`}>
                    {t('admin.order.select_customer')}
                </Button>
            </div>
            {found?.length === 0 ? (
                <p className="text-sm text-gray-500 dark:text-gray-400">{t('admin.order.no_customer_found')}</p>
            ) : null}
            {found && found.length > 0 ? (
                <ul className="max-h-40 overflow-auto text-sm">
                    {found.map((customer) => (
                        <li key={customer.id}>
                            <button
                                type="button"
                                className="text-brand-700 dark:text-brand-300 hover:underline"
                                onClick={() => void pick(customer)}
                                data-testid={`${testId}-pick`}
                            >
                                {customer.name} {customer.email ? `— ${customer.email}` : ''}
                            </button>
                        </li>
                    ))}
                </ul>
            ) : null}
        </div>
    );
}
