import { describe, expect, it } from 'vite-plus/test';

import { buildPageRegistry, createPageResolver, pageName } from './pages';

describe('pageName', () => {
    it('names application pages by their path under resources/js/pages', () => {
        expect(pageName('./pages/Users/Show.tsx')).toBe('Users/Show');
        expect(pageName('./pages/Welcome.tsx')).toBe('Welcome');
    });

    it('names pages of bundled extensions with the extension directory and a double colon', () => {
        expect(pageName('../../extensions/product-rating/resources/js/pages/Reviews.tsx')).toBe(
            'product-rating::Reviews',
        );
        expect(pageName('../../extensions/product-rating/resources/js/components/Stars.tsx')).toBeNull();
    });

    it('names crate pages with the crate directory and a double colon', () => {
        expect(pageName('../../crates/core/resources/js/pages/auth/Login.tsx')).toBe('core::auth/Login');
        expect(pageName('../../crates/shop/resources/js/pages/Dashboard.tsx')).toBe('shop::Dashboard');
    });

    it('ignores files outside both page trees', () => {
        expect(pageName('../../crates/core/resources/js/components/Button.tsx')).toBeNull();
        expect(pageName('./layouts/AdminShell.tsx')).toBeNull();
    });
});

describe('createPageResolver', () => {
    const registry = buildPageRegistry(
        { './pages/Welcome.tsx': async () => ({ default: 'welcome' }) },
        { '../../crates/core/resources/js/pages/Dashboard.tsx': async () => ({ default: 'dashboard' }) },
    );
    const resolve = createPageResolver(registry);

    it('loads application and crate pages by name', async () => {
        await expect(resolve('Welcome')).resolves.toBe('welcome');
        await expect(resolve('core::Dashboard')).resolves.toBe('dashboard');
    });

    it('fails with the missing name instead of rendering nothing', async () => {
        await expect(resolve('core::Missing')).rejects.toThrow('Inertia page not found: core::Missing');
    });
});
