/**
 * AI-DLC: unit seo · story US-SEO-content-meta
 * @aidlc-unit seo
 * @aidlc-story US-SEO-content-meta
 */

import { describe, expect, it } from 'vitest';
import { cut, seoFormValue, seoPreview, seoWarning } from './seoPreview';

describe('seo panel helpers', () => {
    it('builds one entry per language from the server state', () => {
        const value = seoFormValue(
            {
                noindex: true,
                nofollow: false,
                og_image: '/a.png',
                desc: { en: { title: 'T', description: '', canonical: '' } },
            },
            ['en', 'vi'],
        );
        expect(value.noindex).toBe(true);
        expect(value.desc).toEqual([
            { lang: 'en', title: 'T', description: '', canonical: '' },
            { lang: 'vi', title: '', description: '', canonical: '' },
        ]);
        expect(seoFormValue(null, ['en']).desc).toHaveLength(1);
    });

    it('previews the seo values, else the content values, cut like a result page', () => {
        const preview = seoPreview({ title: ' ', description: 'Typed' }, { title: 'x'.repeat(80), description: 'Own' });
        expect(Array.from(preview.title)).toHaveLength(60);
        expect(preview.title.endsWith('…')).toBe(true);
        expect(preview.description).toBe('Typed');
        expect(cut('short', 60)).toBe('short');
    });

    it('warns about noindex and a canonical pointing elsewhere', () => {
        const base = seoFormValue(null, ['en']);
        expect(seoWarning(base, { en: 'https://s/a' })).toBeNull();
        expect(seoWarning({ ...base, noindex: true }, { en: 'https://s/a' })).toBe('noindex');
        const moved = { ...base, desc: [{ lang: 'en', title: '', description: '', canonical: 'https://other/x' }] };
        expect(seoWarning(moved, { en: 'https://s/a' })).toBe('canonical');
        expect(seoWarning(moved, { en: 'https://other/x' })).toBeNull();
        expect(seoWarning(moved, {})).toBe('canonical');
    });
});
