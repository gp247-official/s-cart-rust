/**
 * Unit tests of the catalog screen helpers.
 *
 * @aidlc-unit shop-admin
 */

import { describe, expect, it } from 'vite-plus/test';
import { switchValue } from './listing';
import { parentOptions } from './tree';

describe('switchValue', () => {
    it('posts switches as 1 and 0', () => {
        expect(switchValue(true)).toBe('1');
        expect(switchValue(false)).toBe('0');
    });
});

describe('parentOptions', () => {
    const choices = [
        { id: 'A', label: 'Men', parent: null },
        { id: 'B', label: 'Shirts', parent: 'A' },
        { id: 'C', label: 'Polo', parent: 'B' },
        { id: 'D', label: 'Women', parent: null },
    ];

    it('labels each category with its path', () => {
        expect(parentOptions(choices, null).map((option) => option.label)).toEqual([
            'Men',
            'Men › Shirts',
            'Men › Shirts › Polo',
            'Women',
        ]);
    });

    it('leaves out the edited category and its descendants', () => {
        expect(parentOptions(choices, 'B').map((option) => option.value)).toEqual(['A', 'D']);
    });

    it('survives a loop in old data', () => {
        const loop = [
            { id: 'X', label: 'X', parent: 'Y' },
            { id: 'Y', label: 'Y', parent: 'X' },
        ];
        expect(parentOptions(loop, null)).toHaveLength(2);
    });
});
