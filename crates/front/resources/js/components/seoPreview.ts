/**
 * Pure helpers of the SEO panel: the form value posted under `seo`, and the search-result preview (title and
 * description cut like a result page, falling back to the content's own name and description).
 *
 * AI-DLC: unit seo · story US-SEO-content-meta
 * @aidlc-unit seo
 * @aidlc-story US-SEO-content-meta
 * @aidlc-adr ADR-seo-admin-panel-integration
 */

/** Longest title a result page shows. */
export const PREVIEW_TITLE_MAX = 60;
/** Longest description a result page shows. */
export const PREVIEW_DESCRIPTION_MAX = 160;

/** SEO texts of one language. */
export type SeoText = { lang: string; title: string; description: string; canonical: string };

/** The panel as the form posts it. */
export type SeoPanelValue = { noindex: boolean; nofollow: boolean; og_image: string; desc: SeoText[] };

/** The panel as the server sends it (texts by language code). */
export type SeoPanelState = {
    noindex: boolean;
    nofollow: boolean;
    og_image: string;
    desc: Record<string, { title: string; description: string; canonical: string }>;
    /** Public address of the saved content by language code (empty for a new one). */
    urls?: Record<string, string>;
};

/** The form value of `state` with one entry per language of `codes`. */
export function seoFormValue(state: SeoPanelState | null | undefined, codes: string[]): SeoPanelValue {
    return {
        noindex: Boolean(state?.noindex),
        nofollow: Boolean(state?.nofollow),
        og_image: state?.og_image ?? '',
        desc: codes.map((lang) => ({
            lang,
            title: state?.desc?.[lang]?.title ?? '',
            description: state?.desc?.[lang]?.description ?? '',
            canonical: state?.desc?.[lang]?.canonical ?? '',
        })),
    };
}

/** `text` cut to `max` characters with an ellipsis. */
export function cut(text: string, max: number): string {
    const chars = Array.from(text.trim());
    return chars.length <= max
        ? chars.join('')
        : `${chars
              .slice(0, max - 1)
              .join('')
              .trimEnd()}…`;
}

/** What a search result would show: the SEO values, else the content's own. */
export function seoPreview(
    seo: { title: string; description: string },
    own: { title: string; description: string },
): { title: string; description: string } {
    const title = seo.title.trim() || own.title.trim();
    const description = seo.description.trim() || own.description.trim();
    return { title: cut(title, PREVIEW_TITLE_MAX), description: cut(description, PREVIEW_DESCRIPTION_MAX) };
}

/**
 * Whether the panel asks search engines to drop or re-point the content (worth a warning). A canonical naming the
 * content's own address in that language (`ownUrls`) re-points nothing.
 */
export function seoWarning(value: SeoPanelValue, ownUrls: Record<string, string>): 'noindex' | 'canonical' | null {
    if (value.noindex) {
        return 'noindex';
    }
    const foreign = value.desc.some(
        (text) => text.canonical.trim() !== '' && text.canonical.trim() !== ownUrls[text.lang],
    );
    return foreign ? 'canonical' : null;
}
