/**
 * Unit tests of the shared form inputs: language tab errors, tag text and option filtering.
 *
 * @aidlc-unit admin-shell
 */

import { describe, expect, it } from 'vite-plus/test';
import { languageHasError } from './LanguageTabs';
import { filterOptions } from './SearchableSelect';
import { joinTags, splitTags } from './TagInput';

describe('languageHasError', () => {
    it('finds an error of one language only', () => {
        const errors = { 'descriptions.vi.name': 'Required', sku: 'Taken', 'descriptions.en.name': '' };
        expect(languageHasError(errors, 'descriptions', 'vi')).toBe(true);
        expect(languageHasError(errors, 'descriptions', 'en')).toBe(false);
        expect(languageHasError(errors, 'descriptions', 'v')).toBe(false);
    });
});

describe('splitTags', () => {
    it('trims, drops empty fragments and keeps each tag once', () => {
        expect(splitTags(' Sale, new ,, SALE,  ')).toEqual(['Sale', 'new']);
        expect(joinTags(['a', 'b'])).toBe('a, b');
    });
});

describe('filterOptions', () => {
    const options = [
        { value: '1', label: 'Shirts' },
        { value: '2', label: 'Shoes' },
        { value: '3', label: 'Hats' },
    ];

    it('narrows by label and keeps the chosen option', () => {
        expect(filterOptions(options, 'sh', '').map((o) => o.value)).toEqual(['1', '2']);
        expect(filterOptions(options, 'hat', '1').map((o) => o.value)).toEqual(['1', '3']);
        expect(filterOptions(options, '  ', '')).toHaveLength(3);
    });
});
