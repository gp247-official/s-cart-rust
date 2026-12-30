/**
 * What the signed-in administrator may do, for showing or hiding write buttons (US-RBAC-002,
 * ADR-rbac-permission-route-picker decision 4). The server shares `auth.can`; this file matches `http_uri` entries
 * with the same rules as the server (`rbac::domain::http_uri`) and runs the same test vectors. Hiding is a
 * convenience only: the server checks every request.
 *
 * AI-DLC: unit rbac · story US-RBAC-002
 * @aidlc-unit rbac
 * @aidlc-story US-RBAC-002
 * @aidlc-adr ADR-rbac-permission-route-picker
 */

import { usePage } from '@inertiajs/react';

/** The grants the server shares with every admin page. */
export type AdminCan = {
    administrator: boolean;
    viewAll: boolean;
    /** `http_uri` entries of the administrator's roles and direct permissions (`GET::gp247_admin/role`). */
    rules: string[];
};

const METHODS = ['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS'];

/** `GET` for reading methods (GET, HEAD), `POST` for every other one. */
export function checkedAs(method: string): 'GET' | 'POST' {
    const upper = method.toUpperCase();
    return upper === 'GET' || upper === 'HEAD' ? 'GET' : 'POST';
}

/** Strips slashes at both ends. */
function trimSlashes(value: string): string {
    return value.replace(/^\/+|\/+$/g, '');
}

/** Exact, `base/*` (base or below), `prefix*` (string prefix), `base/{id}` (base or below). */
export function matchesPattern(path: string, pattern: string): boolean {
    if (pattern === path) {
        return true;
    }
    const baseOrBelow = (raw: string) => {
        const base = raw.replace(/\/+$/, '');
        return path === base || path.startsWith(`${base}/`);
    };
    if (pattern.endsWith('/*')) {
        return baseOrBelow(pattern.slice(0, -2));
    }
    if (pattern.endsWith('*')) {
        return path.startsWith(pattern.slice(0, -1));
    }
    if (pattern.endsWith('{id}')) {
        return baseOrBelow(pattern.slice(0, -4));
    }
    return false;
}

/** Whether one `METHOD::pattern` entry grants `method` on `path` (or the route `template`); malformed ones don't. */
export function entryGrants(entry: string, method: string, path: string, template?: string | null): boolean {
    const separator = entry.indexOf('::');
    if (separator < 0) {
        return false;
    }
    const ruleMethod = entry.slice(0, separator).trim().toUpperCase();
    const pattern = trimSlashes(entry.slice(separator + 2).trim());
    if (pattern === '' || (ruleMethod !== 'ANY' && !METHODS.includes(ruleMethod))) {
        return false;
    }
    if (ruleMethod !== 'ANY' && ruleMethod !== checkedAs(method)) {
        return false;
    }
    const target = trimSlashes(path);
    return (
        matchesPattern(target, pattern) ||
        (ruleMethod !== 'ANY' && template !== undefined && template !== null && trimSlashes(template) === pattern)
    );
}

/** Whether the comma-separated `httpUri` grants `method` on `path`. */
export function httpUriGrants(httpUri: string, method: string, path: string, template?: string | null): boolean {
    return httpUri
        .split(',')
        .map((entry) => entry.trim())
        .filter((entry) => entry !== '')
        .some((entry) => entryGrants(entry, method, path, template));
}

/** Whether `can` allows `method` on the full admin `path` (`/gp247_admin/role`). */
export function can(grants: AdminCan | null | undefined, method: string, path: string): boolean {
    if (!grants) {
        return false;
    }
    if (grants.administrator) {
        return true;
    }
    if (grants.viewAll && checkedAs(method) === 'GET') {
        return true;
    }
    return grants.rules.some((entry) => entryGrants(entry, method, path));
}

/** Whether the signed-in account holds the `administrator` role, from the shared `auth.can`. */
export function useAdministrator(): boolean {
    const auth = usePage().props.auth as { can?: AdminCan } | undefined;
    return auth?.can?.administrator === true;
}

/** Whether the signed-in administrator may `method` the full admin `path`, from the shared `auth.can`. */
export function useCan(method: string, path: string): boolean {
    const auth = usePage().props.auth as { can?: AdminCan } | undefined;
    return can(auth?.can, method, path);
}
