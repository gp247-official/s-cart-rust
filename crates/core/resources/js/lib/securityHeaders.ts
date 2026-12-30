/**
 * Rules of the security headers screen that the browser applies before the server checks them again.
 *
 * @aidlc-unit security-headers
 * @aidlc-story US-security-headers-hsts-opt-in
 */

/** Values of the security headers form. */
export type SecurityHeaderSettings = {
    frame: boolean;
    nosniff: boolean;
    referrer: boolean;
    permissions: boolean;
    hsts_enabled: boolean;
    hsts_max_age: number;
    hsts_subdomains: boolean;
    hsts_preload: boolean;
};

/** One `max-age` step offered by the server. */
export type HstsStep = { seconds: number; label: string; at_least_a_year: boolean };

/**
 * Whether saving `next` over `saved` makes browsers remember "HTTPS only" longer than now (switching HSTS on, or a
 * longer period), which deserves a confirmation.
 *
 * @param saved - Settings in force.
 * @param next - Settings about to be saved.
 * @returns `true` when the owner must confirm.
 */
export function raisesHsts(saved: SecurityHeaderSettings, next: SecurityHeaderSettings): boolean {
    return next.hsts_enabled && (!saved.hsts_enabled || next.hsts_max_age > saved.hsts_max_age);
}

/**
 * Whether `preload` may be chosen: it needs every subdomain and a period of at least one year.
 *
 * @param settings - Current form values.
 * @param steps - Steps offered by the server.
 * @returns `true` when `preload` can be ticked.
 */
export function preloadAllowed(settings: SecurityHeaderSettings, steps: HstsStep[]): boolean {
    const step = steps.find((candidate) => candidate.seconds === settings.hsts_max_age);
    return settings.hsts_subdomains && Boolean(step?.at_least_a_year);
}
