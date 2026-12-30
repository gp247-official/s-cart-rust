/**
 * Shapes of the address block contract (ADR-shop-address-form-block-react-jinja): the public field set the server
 * resolves and the answers of the read-only address endpoints.
 *
 * AI-DLC: unit shop-address · story US-shop-address-dependent-select
 * @aidlc-unit shop-address
 * @aidlc-story US-shop-address-dependent-select
 * @aidlc-adr ADR-shop-address-form-block-react-jinja
 */

/** How a field is entered. */
export type InputKind = 'text' | 'select' | 'lookup';

/** One field of an address form. */
export type AddressField = {
    name: string;
    show: boolean;
    required: boolean;
    label: string;
    input: InputKind;
    component: string | null;
    parent_field: string | null;
    editable: boolean;
};

/** Fields of a country's address form. */
export type AddressSchema = {
    country: string | null;
    provider: string | null;
    strict: boolean;
    data_version: string;
    fields: AddressField[];
};

/** One choice of a list. */
export type AddressOption = { code: string; name: string };

/** Answer of `address/options`. */
export type OptionsAnswer = { options: AddressOption[]; fallback: boolean };

/** One postcode result: component key => value. */
export type AddressSuggestion = { components: Record<string, { code: string | null; name: string }> };

/** Answer of `address/lookup`. */
export type LookupAnswer = { suggestions: AddressSuggestion[]; fallback: boolean };

/** Values of the block: field => name, `<field>_code` => code. */
export type AddressValues = Record<string, string>;
