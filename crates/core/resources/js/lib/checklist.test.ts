import { describe, expect, it } from 'vitest';
import { parseChecklist, serializeChecklist, toggleChoice } from './checklist';

const options = [{ value: 'register' }, { value: 'checkout' }, { value: 'contact' }];

describe('checklist settings', () => {
    it('reads a stored list and treats anything else as nothing chosen', () => {
        expect(parseChecklist('["checkout"]')).toEqual(['checkout']);
        expect(parseChecklist('')).toEqual([]);
        expect(parseChecklist('{"a":1}')).toEqual([]);
        expect(parseChecklist('[1,"contact"]')).toEqual(['contact']);
    });

    it('stores the chosen values in option order, each once', () => {
        expect(serializeChecklist(options, ['contact', 'register', 'contact'])).toBe('["register","contact"]');
        expect(serializeChecklist(options, [])).toBe('[]');
    });

    it('toggles one value', () => {
        expect(toggleChoice(['register'], 'checkout')).toEqual(['register', 'checkout']);
        expect(toggleChoice(['register', 'checkout'], 'register')).toEqual(['checkout']);
    });
});
