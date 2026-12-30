import { describe, expect, it } from 'vitest';
import { choiceRows, initialCustomValues, serializeChoices, splitCustomValues } from './customField';

describe('custom field choices', () => {
    it('opens a stored list in typed order and an unreadable one as an empty row', () => {
        expect(choiceRows('{"red":"Red","blue":"Blue"}')).toEqual([
            { value: 'red', label: 'Red' },
            { value: 'blue', label: 'Blue' },
        ]);
        expect(choiceRows('red,blue')).toEqual([{ value: '', label: '' }]);
        expect(choiceRows(null)).toEqual([{ value: '', label: '' }]);
    });

    it('stores rows with a value, the label defaulting to the value', () => {
        const stored = serializeChoices([
            { value: ' s ', label: '' },
            { value: '', label: 'ignored' },
            { value: 'm', label: 'Medium' },
        ]);
        expect(stored).toBe('{"s":"s","m":"Medium"}');
    });

    it('keeps the typed order of values that look like numbers', () => {
        const stored = serializeChoices([
            { value: '2', label: 'Two' },
            { value: '1', label: 'One "quoted"' },
            { value: 'x', label: '' },
        ]);
        expect(stored).toBe('{"2":"Two","1":"One \\"quoted\\"","x":"x"}');
        expect(choiceRows(stored)).toEqual([
            { value: '2', label: 'Two' },
            { value: '1', label: 'One "quoted"' },
            { value: 'x', label: 'x' },
        ]);
        expect(choiceRows('{"b":"B","b":"again"}')).toEqual([{ value: 'b', label: 'again' }]);
    });

    it('starts checkbox values as a list', () => {
        const values = initialCustomValues([
            { code: 'sizes', option: 'checkbox', value: 's,m' },
            { code: 'note', option: 'text', value: 'hi' },
            { code: 'none', option: 'checkbox', value: '' },
        ]);
        expect(values).toEqual({ sizes: ['s', 'm'], note: 'hi', none: [] });
    });

    it('posts single values and ticked lists apart', () => {
        expect(splitCustomValues({ sizes: ['s', 'm'], note: 'hi' })).toEqual({
            custom_fields: { note: 'hi' },
            custom_field_lists: { sizes: ['s', 'm'] },
        });
    });
});
