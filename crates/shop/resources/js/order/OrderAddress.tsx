/**
 * Address of an order being created or edited: the admin address block with its field set loaded again when the country
 * changes (the previous fields stay while it loads or when it fails; the server checks the address anyway).
 *
 * AI-DLC: unit shop-admin · story US-SADM-address-city-district
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-address-city-district
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { useEffect, useState } from 'react';
import { AddressFields, type BlockTexts } from '../address/AddressFields';
import { endpointUrl } from '../address/combobox';
import type { AddressOption, AddressSchema, AddressValues } from '../address/types';

/** The address block as the server sends it. */
export type AddressBlock = {
    schema: AddressSchema;
    values: AddressValues;
    countries: AddressOption[];
    texts: BlockTexts;
    endpoint: string;
    locale: string;
};

type Props = {
    block: AddressBlock;
    values: AddressValues;
    onChange: (values: AddressValues) => void;
    errors: Record<string, string | undefined>;
    testArea: string;
};

/** The address block of an order form. */
export function OrderAddress({ block, values, onChange, errors, testArea }: Props) {
    const [schema, setSchema] = useState(block.schema);
    const country = values.country ?? '';
    const { endpoint, locale } = block;
    useEffect(() => {
        if (country === '' || country === (schema.country ?? '')) return undefined;
        let current = true;
        void fetch(endpointUrl(endpoint, 'schema', { country, context: 'admin_order', lang: locale }), {
            headers: { Accept: 'application/json' },
        })
            .then((response) => (response.ok ? (response.json() as Promise<AddressSchema>) : null))
            .then((next) => {
                if (current && next) setSchema({ ...next, country });
            })
            .catch(() => undefined);
        return () => {
            current = false;
        };
    }, [country, schema.country, endpoint, locale]);
    return (
        <AddressFields
            schema={schema}
            endpoint={endpoint}
            locale={locale}
            countries={block.countries}
            values={values}
            onChange={onChange}
            texts={block.texts}
            errors={errors}
            testArea={testArea}
        />
    );
}
