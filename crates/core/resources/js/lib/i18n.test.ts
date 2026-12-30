import { describe, expect, it, vi } from 'vite-plus/test';
import { cachedDictionary, currentDictionary, loadDictionary, translate, plainLabel } from './i18n';

describe('translate', () => {
    const dictionary = { 'admin.login_too_many_attempts': 'Try again in :seconds seconds.', 'admin.logout': 'Logout' };

    it('returns the text of a known key', () => {
        expect(translate(dictionary, 'admin.logout')).toBe('Logout');
    });

    it('replaces named placeholders and leaves unknown ones as written', () => {
        expect(translate(dictionary, 'admin.login_too_many_attempts', { seconds: 42 })).toBe(
            'Try again in 42 seconds.',
        );
        expect(translate(dictionary, 'admin.login_too_many_attempts')).toBe('Try again in :seconds seconds.');
    });

    it('shows the key itself when the dictionary lacks it', () => {
        expect(translate(dictionary, 'admin.unknown')).toBe('admin.unknown');
        expect(translate(dictionary, 'toString')).toBe('toString');
    });
});

describe('loadDictionary', () => {
    it('fetches a URL once and shares the result', async () => {
        const fetcher = vi.fn(async () => new Response(JSON.stringify({ a: 'A' }), { status: 200 }));
        const first = await loadDictionary('/admin/i18n/en/1', fetcher as unknown as typeof fetch);
        const second = await loadDictionary('/admin/i18n/en/1', fetcher as unknown as typeof fetch);
        expect(first).toEqual({ a: 'A' });
        expect(second).toBe(first);
        expect(fetcher).toHaveBeenCalledTimes(1);
    });

    it('forgets a failed load so the next call retries', async () => {
        const failing = vi.fn(async () => new Response('', { status: 500 }));
        await expect(loadDictionary('/admin/i18n/en/2', failing as unknown as typeof fetch)).rejects.toThrow('500');
        const working = vi.fn(async () => new Response('{}', { status: 200 }));
        await expect(loadDictionary('/admin/i18n/en/2', working as unknown as typeof fetch)).resolves.toEqual({});
    });
});

describe('cachedDictionary', () => {
    it('knows a dictionary only once it has loaded, never after a failed load', async () => {
        expect(cachedDictionary('/admin/i18n/vi/3')).toBeUndefined();
        const fetcher = vi.fn(async () => new Response(JSON.stringify({ 'action.save': 'Lưu lại' }), { status: 200 }));
        await loadDictionary('/admin/i18n/vi/3', fetcher as unknown as typeof fetch);
        expect(cachedDictionary('/admin/i18n/vi/3')).toEqual({ 'action.save': 'Lưu lại' });

        const failing = vi.fn(async () => new Response('', { status: 500 }));
        await expect(loadDictionary('/admin/i18n/vi/4', failing as unknown as typeof fetch)).rejects.toThrow();
        expect(cachedDictionary('/admin/i18n/vi/4')).toBeUndefined();
    });
});

describe('currentDictionary', () => {
    it('renders with keys as labels when there is no dictionary URL', () => {
        expect(currentDictionary(null, null)).toEqual({});
    });

    it('waits for the first dictionary, then keeps the previous one while another language loads', () => {
        expect(currentDictionary('/admin/i18n/ja/5', null)).toBeNull();
        const english = { 'action.save': 'Save' };
        expect(currentDictionary('/admin/i18n/ja/5', { url: '/admin/i18n/en/5', dictionary: english })).toBe(english);
    });

    it('uses a dictionary already loaded by another component at once', async () => {
        const fetcher = vi.fn(async () => new Response(JSON.stringify({ 'action.save': '保存' }), { status: 200 }));
        const japanese = await loadDictionary('/admin/i18n/ja/6', fetcher as unknown as typeof fetch);
        expect(currentDictionary('/admin/i18n/ja/6', null)).toBe(japanese);
        expect(currentDictionary('/admin/i18n/ja/6', { url: '/admin/i18n/en/6', dictionary: {} })).toBe(japanese);
    });
});

describe('plainLabel', () => {
    it('drops the drawings some S-Cart labels hold', () => {
        expect(plainLabel('Url customize <span class="seo" title="SEO"><i class="fa fa-coffee"></i></span>')).toBe(
            'Url customize',
        );
        expect(plainLabel('Price < 5')).toBe('Price < 5');
    });
});
