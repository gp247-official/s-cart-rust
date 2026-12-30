import { describe, expect, it } from 'vite-plus/test';

import { statusMessage, storePickerVisible } from './types';

describe('storePickerVisible', () => {
    it('shows the store picker only to a root administrator of a multi-store site', () => {
        expect(storePickerVisible({ id: '1', isRoot: true, scopeActive: true })).toBe(true);
        expect(storePickerVisible({ id: '1', isRoot: true, scopeActive: false })).toBe(false);
        expect(storePickerVisible({ id: 'STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V', isRoot: false, scopeActive: true })).toBe(
            false,
        );
    });
});

describe('statusMessage', () => {
    it('prefers the flashed status, then the notice of an expired form', () => {
        const expired = 'The page expired. Please submit the form again.';
        expect(statusMessage({ flash: { status: 'Saved.' }, props: { pageExpired: expired } })).toBe('Saved.');
        expect(statusMessage({ flash: {}, props: { pageExpired: expired } })).toBe(expired);
        expect(statusMessage({ flash: { status: 42 }, props: { pageExpired: null } })).toBeUndefined();
        expect(statusMessage({ props: {} })).toBeUndefined();
    });
});
