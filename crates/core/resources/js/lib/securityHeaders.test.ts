import { describe, expect, it } from 'vitest';
import { preloadAllowed, raisesHsts, type HstsStep, type SecurityHeaderSettings } from './securityHeaders';

const base: SecurityHeaderSettings = {
    frame: true,
    nosniff: true,
    referrer: true,
    permissions: true,
    hsts_enabled: false,
    hsts_max_age: 300,
    hsts_subdomains: false,
    hsts_preload: false,
};
const steps: HstsStep[] = [
    { seconds: 300, label: 'five minutes', at_least_a_year: false },
    { seconds: 31536000, label: 'one year', at_least_a_year: true },
];

describe('security headers screen rules', () => {
    it('asks for confirmation when HSTS is switched on or its period grows', () => {
        expect(raisesHsts(base, { ...base, hsts_enabled: true })).toBe(true);
        const on = { ...base, hsts_enabled: true };
        expect(raisesHsts(on, { ...on, hsts_max_age: 31536000 })).toBe(true);
        expect(raisesHsts(on, on)).toBe(false);
        expect(raisesHsts({ ...on, hsts_max_age: 31536000 }, on)).toBe(false);
        expect(raisesHsts(on, { ...on, hsts_enabled: false })).toBe(false);
    });

    it('allows preload only with every subdomain and at least one year', () => {
        expect(preloadAllowed({ ...base, hsts_subdomains: true, hsts_max_age: 31536000 }, steps)).toBe(true);
        expect(preloadAllowed({ ...base, hsts_subdomains: false, hsts_max_age: 31536000 }, steps)).toBe(false);
        expect(preloadAllowed({ ...base, hsts_subdomains: true, hsts_max_age: 300 }, steps)).toBe(false);
        expect(preloadAllowed({ ...base, hsts_subdomains: true, hsts_max_age: 42 }, steps)).toBe(false);
    });
});
