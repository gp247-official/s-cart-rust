/**
 * Pure helpers of the role, permission and administrator forms: the checkbox list keeps the order of its choices
 * and filters on label or hint, and the permission form posts picked entries before typed custom lines.
 *
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-003
 */

import { describe, expect, it } from 'vitest';
import { filtered, toggled } from '../components/CheckboxList';
import { postedEntries } from '../pages/rbac/Permissions';

const choices = [
    { id: '1', label: 'Orders', hint: 'GET::gp247_admin/order' },
    { id: '2', label: 'Products' },
    { id: '3', label: 'Customers' },
];

describe('CheckboxList helpers', () => {
    it('toggling keeps the order of the choices', () => {
        expect(toggled(choices, ['3'], '1')).toEqual(['1', '3']);
        expect(toggled(choices, ['1', '3'], '1')).toEqual(['3']);
    });

    it('the filter matches label or hint, ignoring case and outer spaces', () => {
        expect(filtered(choices, '  ORDER ').map((choice) => choice.id)).toEqual(['1']);
        expect(filtered(choices, 'gp247_admin').map((choice) => choice.id)).toEqual(['1']);
        expect(filtered(choices, '')).toHaveLength(3);
    });
});

describe('postedEntries', () => {
    it('posts picked entries, then non-empty custom lines split on new lines or commas', () => {
        expect(postedEntries(['GET::gp247_admin/role'], ' POST::a \n\n ANY::b/*, GET::c ')).toEqual([
            'GET::gp247_admin/role',
            'POST::a',
            'ANY::b/*',
            'GET::c',
        ]);
        expect(postedEntries([], '   ')).toEqual([]);
    });
});
