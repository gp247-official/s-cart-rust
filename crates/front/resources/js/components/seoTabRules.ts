/**
 * Rules of the two tabs of a form with SEO settings: which of them holds a refused field.
 *
 * AI-DLC: unit seo · story US-SEO-001
 * @aidlc-unit seo
 * @aidlc-story US-SEO-001
 */

/** Tabs of a form, as in S-Cart: the content itself, and how search engines show it. */
export type SeoTab = 'general' | 'seo';

/** The tabs holding a refused field, in the order they stand. */
export function tabsRefused(errors: Partial<Record<string, string>>): SeoTab[] {
    const names = Object.keys(errors).filter((name) => errors[name]);
    const ofSeo = (name: string) => name === 'seo' || name.startsWith('seo.');
    const tabs: SeoTab[] = [];
    if (names.some((name) => !ofSeo(name))) {
        tabs.push('general');
    }
    if (names.some(ofSeo)) {
        tabs.push('seo');
    }
    return tabs;
}

/** The tab to show after `errors` arrived on tab `current`: another one only when nothing on this one is refused. */
export function tabAfter(current: SeoTab, errors: Partial<Record<string, string>>): SeoTab {
    const refused = tabsRefused(errors);
    return refused.length === 0 || refused.includes(current) ? current : (refused[0] ?? current);
}
