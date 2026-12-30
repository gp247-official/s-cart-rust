/**
 * Unit tests of the address block rules.
 *
 * @aidlc-unit shop-address
 */

import { describe, expect, it } from 'vite-plus/test';
import {
    applySuggestion,
    changeCountry,
    choose,
    descendants,
    endpointUrl,
    filterChoices,
    moveHighlight,
    parentTyped,
    waitsForParent,
} from './combobox';
import { fold, matches } from './fold';
import type { AddressField } from './types';

const field = (name: string, parent: string | null, component: string | null = name): AddressField => ({
    name,
    show: true,
    required: false,
    label: name,
    input: component ? 'select' : 'text',
    component,
    parent_field: parent,
    editable: false,
});

const fields = [field('city', null), field('ward', 'city'), field('address3', 'ward'), field('address1', null, null)];

describe('fold', () => {
    it('ignores accents, case, đ and punctuation', () => {
        expect(fold('Thành phố Hồ Chí Minh')).toBe('thanh pho ho chi minh');
        expect(fold('ĐỐNG ĐA')).toBe('dong da');
        expect(fold('Ba-Đình,  ')).toBe('ba dinh');
        expect(matches('Phường Sài Gòn', 'sai gon')).toBe(true);
        expect(matches('Thành phố Hồ Chí Minh', 'ho chi minh')).toBe(true);
        expect(matches('Phường Ba Đình', 'dinh ba')).toBe(false);
        expect(matches('anything', '  ')).toBe(true);
    });
});

describe('combobox', () => {
    it('filters choices and wraps the highlight', () => {
        const options = [
            { code: '01', name: 'Thành phố Hà Nội' },
            { code: '79', name: 'Thành phố Hồ Chí Minh' },
        ];
        expect(filterChoices(options, 'ha noi').map((o) => o.code)).toEqual(['01']);
        expect(filterChoices(options, 'xyz')).toEqual([]);
        expect(moveHighlight(-1, 'ArrowDown', 2)).toBe(0);
        expect(moveHighlight(1, 'ArrowDown', 2)).toBe(0);
        expect(moveHighlight(0, 'ArrowUp', 2)).toBe(1);
        expect(moveHighlight(0, 'Enter', 2)).toBe(0);
        expect(moveHighlight(3, 'ArrowDown', 0)).toBe(-1);
    });

    it('clears every level below a changed parent', () => {
        expect(descendants(fields, 'city')).toEqual(['ward', 'address3']);
        const values = {
            city: 'A',
            city_code: '1',
            ward: 'B',
            ward_code: '2',
            address3: 'C',
            address3_code: '3',
            address1: 'x',
        };
        const next = choose(fields, values, 'city', { code: '9', name: 'Z' });
        expect(next).toMatchObject({ city: 'Z', city_code: '9', ward: '', ward_code: '', address3: '', address1: 'x' });
        expect(values.ward).toBe('B');
        expect(waitsForParent(fields[1], next)).toBe(false);
        expect(waitsForParent(fields[2], next)).toBe(true);
        expect(waitsForParent(fields[1], { city_code: '' })).toBe(true);
        expect(waitsForParent(fields[0], {})).toBe(false);
    });

    it('a country change clears mapped fields and keeps typed ones', () => {
        const next = changeCountry(fields, { city: 'A', city_code: '1', address1: 'street' }, 'JP');
        expect(next).toMatchObject({ country: 'JP', city: '', city_code: '', address1: 'street' });
    });
});

describe('typed parents and postcode results', () => {
    it('a parent typed by hand makes its child typed, an empty parent makes it wait', () => {
        expect(parentTyped(fields[1], { city: 'Hà Nội', city_code: '' })).toBe(true);
        expect(waitsForParent(fields[1], { city: 'Hà Nội', city_code: '' })).toBe(false);
        expect(parentTyped(fields[1], { city: '', city_code: '' })).toBe(false);
        expect(waitsForParent(fields[1], { city: '', city_code: '' })).toBe(true);
        expect(parentTyped(fields[1], { city: 'Hà Nội', city_code: '01' })).toBe(false);
    });

    it('a postcode result fills its fields and clears the levels below them it does not fill', () => {
        const next = applySuggestion(
            fields,
            { city: 'Old', city_code: 'o', ward: 'Old ward', ward_code: 'w', address3: 'x', address3_code: 'x' },
            { components: { city: { code: '13', name: 'Tokyo' } } },
        );
        expect(next).toMatchObject({ city: 'Tokyo', city_code: '13', ward: '', ward_code: '', address3: '' });
        const both = applySuggestion(
            fields,
            {},
            {
                components: { city: { code: '13', name: 'Tokyo' }, ward: { code: null, name: 'Chiyoda' } },
            },
        );
        expect(both).toMatchObject({ city: 'Tokyo', ward: 'Chiyoda', ward_code: '' });
    });

    it('endpoint URLs leave empty parameters out', () => {
        expect(endpointUrl('/address', 'options', { country: 'VN', parent: '', lang: 'vi' })).toBe(
            '/address/options?country=VN&lang=vi',
        );
    });
});
