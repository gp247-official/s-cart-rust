/**
 * Search keys of address names: lower case without diacritics (Vietnamese `đ` included), every run of other
 * characters one space, so "Hồ Chí Minh", "ho chi minh" and "HO-CHI-MINH" give the same key.
 *
 * AI-DLC: unit shop-address · story US-shop-address-dependent-select
 * @aidlc-unit shop-address
 * @aidlc-story US-shop-address-dependent-select
 */

/** `text` folded for accent- and case-insensitive comparison. */
export function fold(text: string): string {
    return text
        .normalize('NFD')
        .replace(/\p{M}/gu, '')
        .toLowerCase()
        .replace(/đ/g, 'd')
        .replace(/[^\p{L}\p{N}]+/gu, ' ')
        .trim();
}

/** Whether `name` contains what was typed (`query`), ignoring accents, case and punctuation. */
export function matches(name: string, query: string): boolean {
    const wanted = fold(query);
    return wanted === '' || fold(name).includes(wanted);
}
