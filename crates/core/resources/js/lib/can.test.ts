/**
 * The client matcher runs the same `http_uri` vectors as the server (`crates/core/tests/vectors/rbac_http-uri.json`),
 * so a button is hidden exactly when the server would refuse the request.
 *
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-002
 */

import { describe, expect, it } from 'vitest';
import vectors from '../../../tests/vectors/rbac_http-uri.json';
import { can, checkedAs, httpUriGrants } from './can';

type Case = {
    name: string;
    input: { http_uri: string; method: string; path: string; template?: string | null };
    expected: { granted: boolean };
};

describe('http_uri vectors shared with the server', () => {
    for (const testCase of vectors.cases as Case[]) {
        it(testCase.name, () => {
            const { http_uri: httpUri, method, path, template } = testCase.input;
            expect(httpUriGrants(httpUri, method, path, template)).toBe(testCase.expected.granted);
        });
    }
});

describe('can', () => {
    it('administrators may do everything, view.all only reads', () => {
        expect(can({ administrator: true, viewAll: false, rules: [] }, 'POST', '/gp247_admin/role')).toBe(true);
        const viewer = { administrator: false, viewAll: true, rules: [] };
        expect(can(viewer, 'GET', '/gp247_admin/role')).toBe(true);
        expect(can(viewer, 'POST', '/gp247_admin/role')).toBe(false);
    });

    it('staff may do what one of their entries grants', () => {
        const staff = { administrator: false, viewAll: false, rules: ['ANY::gp247_admin/role/*', 'nonsense'] };
        expect(can(staff, 'POST', '/gp247_admin/role/3')).toBe(true);
        expect(can(staff, 'DELETE', '/gp247_admin/role')).toBe(true);
        expect(can(staff, 'POST', '/gp247_admin/permission')).toBe(false);
        expect(can(null, 'GET', '/gp247_admin')).toBe(false);
    });

    it('reading methods are checked as GET and the others as POST', () => {
        expect(checkedAs('head')).toBe('GET');
        expect(checkedAs('patch')).toBe('POST');
    });
});
