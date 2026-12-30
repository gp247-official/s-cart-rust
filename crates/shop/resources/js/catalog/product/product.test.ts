/**
 * Unit tests of the product form helpers.
 *
 * @aidlc-unit shop-admin
 */

import { describe, expect, it } from 'vite-plus/test';
import { changed, without } from './ProductParts';
import { initialData, productsBase, shows, submitUrl, type Gates } from './types';

const gates = (off: string[] = []): Gates => ({
    fields: Object.fromEntries(
        ['price', 'cost', 'stock', 'brand', 'supplier', 'promotion', 'attribute', 'tags'].map((field) => [
            field,
            { enabled: !off.includes(field), required: false },
        ]),
    ),
    kinds: true,
    decimalQuantities: false,
});

describe('shows', () => {
    it('hides switched-off fields and the selling fields of a group', () => {
        expect(shows(gates(), 'price', '0')).toBe(true);
        expect(shows(gates(['price']), 'price', '0')).toBe(false);
        expect(shows(gates(), 'price', '2')).toBe(false);
        expect(shows(gates(), 'attribute', '1')).toBe(false);
        expect(shows(gates(), 'tags', '2')).toBe(true);
        expect(shows(gates(), 'unknown', '0')).toBe(true);
    });
});

describe('form addresses', () => {
    it('posts a new product to the list path and an edit to its edit path', () => {
        expect(productsBase('/gp247_admin/product/build_create')).toBe('/gp247_admin/product');
        expect(productsBase('/gp247_admin/product/edit/PRD-1')).toBe('/gp247_admin/product');
        expect(submitUrl('/gp247_admin/product/create', null)).toBe('/gp247_admin/product');
        expect(submitUrl('/gp247_admin/product/edit/PRD-1', { id: 'PRD-1' } as never)).toBe(
            '/gp247_admin/product/edit/PRD-1',
        );
    });
});

describe('initialData', () => {
    it('starts a new product of the page kind with every language and the chosen store', () => {
        const data = initialData({
            product: null,
            kind: '1',
            storeId: '1',
            languages: [
                { code: 'en', name: 'English' },
                { code: 'vi', name: 'Tiếng Việt' },
            ],
        });
        expect(data.kind).toBe('1');
        expect(Object.keys(data.descriptions)).toEqual(['en', 'vi']);
        expect(data.tax_id).toBe('auto');
        expect(data.store_id).toBe('1');
        expect(data.promotion_use).toBe('0');
    });
});

describe('row helpers', () => {
    it('remove and change one row without touching the others', () => {
        const rows = [{ a: 1 }, { a: 2 }, { a: 3 }];
        expect(without(rows, 1)).toEqual([{ a: 1 }, { a: 3 }]);
        expect(changed(rows, 2, { a: 9 })).toEqual([{ a: 1 }, { a: 2 }, { a: 9 }]);
        expect(rows[2].a).toBe(3);
    });
});
