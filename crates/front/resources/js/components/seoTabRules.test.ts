import { describe, expect, it } from 'vite-plus/test';

import { tabAfter, tabsRefused } from './seoTabRules';

describe('the tabs of a form with SEO settings', () => {
    it('are marked when one of their fields is refused', () => {
        expect(tabsRefused({})).toEqual([]);
        expect(tabsRefused({ sku: 'Required' })).toEqual(['general']);
        expect(tabsRefused({ 'seo.desc.vi.title': 'Too long' })).toEqual(['seo']);
        expect(tabsRefused({ 'seo.og_image': 'Unknown', 'descriptions.vi.name': 'Required' })).toEqual([
            'general',
            'seo',
        ]);
        expect(tabsRefused({ sku: undefined })).toEqual([]);
    });

    it('change only when nothing on the open one is refused', () => {
        expect(tabAfter('general', {})).toBe('general');
        expect(tabAfter('general', { 'seo.og_image': 'Unknown' })).toBe('seo');
        expect(tabAfter('seo', { alias: 'Taken' })).toBe('general');
        expect(tabAfter('seo', { alias: 'Taken', 'seo.og_image': 'Unknown' })).toBe('seo');
    });
});
