/**
 * AI-DLC: unit seo · story US-SEO-006
 * @aidlc-unit seo
 * @aidlc-story US-SEO-006
 */

import { describe, expect, it } from 'vitest';
import { listUrl, pageCount } from './seoList';

describe('seo list helpers', () => {
    it('writes only the state that differs from the default', () => {
        expect(listUrl('/a/seo_redirect', { q: '', page: 1, edit: null })).toBe('/a/seo_redirect');
        expect(listUrl('/a/seo_redirect', { q: 'old page', page: 3, edit: 7 })).toBe(
            '/a/seo_redirect?q=old+page&page=3&edit=7',
        );
    });

    it('counts pages of a total', () => {
        expect(pageCount(0, 20)).toBe(1);
        expect(pageCount(41, 20)).toBe(3);
    });
});
