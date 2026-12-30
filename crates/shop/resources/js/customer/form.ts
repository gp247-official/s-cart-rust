/**
 * Customer form helpers: which errors belong to the address block, and how a customer is named in a list.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-004
 * @aidlc-adr ADR-shop-admin-customer-write-service
 */

/** Errors of the address block (`address.<field>` on the server), keyed by field for the block. */
export function addressErrors(errors: Partial<Record<string, string>>): Record<string, string | undefined> {
    const prefix = 'address.';
    return Object.fromEntries(
        Object.entries(errors)
            .filter(([key]) => key.startsWith(prefix))
            .map(([key, message]) => [key.slice(prefix.length), message]),
    );
}

/** Display name of a customer: first and last name, without stray spaces. */
export function fullName(firstName: string, lastName: string | null): string {
    return `${firstName} ${lastName ?? ''}`.trim();
}

/** One line of an address for the address book: the filled parts, most specific first. */
export function addressLine(parts: (string | null | undefined)[]): string {
    return parts
        .map((part) => (part ?? '').trim())
        .filter((part) => part !== '')
        .join(', ');
}
