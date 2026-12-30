import { describe, expect, it } from 'vite-plus/test';

import { writesRawHtml } from '../pages/layout_block/Index';

describe('the password on the form of a layout block', () => {
    it('is asked when raw HTML is new or changed', () => {
        expect(writesRawHtml(null, { type: 'html', text: '' })).toBe(true);
        expect(writesRawHtml({ type: 'html', text: '<p>one</p>' }, { type: 'html', text: '<p>two</p>' })).toBe(true);
        expect(writesRawHtml({ type: 'view', text: 'banner' }, { type: 'html', text: 'banner' })).toBe(true);
    });

    it('is not asked for a block that keeps its HTML, or holds none', () => {
        expect(writesRawHtml({ type: 'html', text: '<p>one</p>' }, { type: 'html', text: '<p>one</p>' })).toBe(false);
        expect(writesRawHtml({ type: 'html', text: null }, { type: 'html', text: '' })).toBe(false);
        expect(writesRawHtml({ type: 'html', text: '<p>one</p>' }, { type: 'view', text: 'banner' })).toBe(false);
        expect(writesRawHtml(null, { type: 'page', text: 'about' })).toBe(false);
    });
});
