/**
 * Times of the payment request screens: the server stores and sends instants (RFC 3339, UTC); the administrator reads
 * and types them in the browser's own time zone.
 *
 * AI-DLC: unit payment-request · story US-payment-request-admin-screen
 * @aidlc-unit payment-request
 * @aidlc-story US-payment-request-admin-screen
 */

/** Two digits. */
function pad(value: number): string {
    return String(value).padStart(2, '0');
}

/** `datetime-local` value (`YYYY-MM-DDTHH:mm`, browser time zone) of an instant; empty for none or an invalid one. */
export function toLocalInput(value: string | null | Date): string {
    if (value === null || value === '') {
        return '';
    }
    const at = value instanceof Date ? value : new Date(value);
    if (Number.isNaN(at.getTime())) {
        return '';
    }
    return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}T${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

/** Instant (RFC 3339, UTC) of a `datetime-local` value typed in the browser time zone; empty stays empty. */
export function fromLocalInput(value: string): string {
    if (value.trim() === '') {
        return '';
    }
    const at = new Date(value);
    return Number.isNaN(at.getTime()) ? value : at.toISOString();
}

/** Short date and time of an instant in the browser time zone (`YYYY-MM-DD HH:mm`). */
export function shortTime(value: string | null): string {
    return toLocalInput(value).replace('T', ' ');
}
