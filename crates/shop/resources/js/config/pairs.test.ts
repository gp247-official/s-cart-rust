import { describe, expect, it } from 'vitest';
import { fieldRows, isFieldTable } from './pairs';

describe('shop settings field rows', () => {
    it('joins each required switch to its field, in declaration order', () => {
        const rows = fieldRows([
            { key: 'customer_lastname' },
            { key: 'customer_lastname_required' },
            { key: 'product_kind' },
            { key: 'customer_phone' },
            { key: 'customer_phone_required' },
        ]);
        expect(rows.map((row) => [row.field.key, row.required?.key ?? null])).toEqual([
            ['customer_lastname', 'customer_lastname_required'],
            ['product_kind', null],
            ['customer_phone', 'customer_phone_required'],
        ]);
    });

    it('keeps a lone key ending in _required as its own row', () => {
        expect(fieldRows([{ key: 'something_required' }])).toHaveLength(1);
    });

    it('draws only the field sections as tables', () => {
        expect(isFieldTable('customer_fields')).toBe(true);
        expect(isFieldTable('customer_general')).toBe(false);
    });
});
