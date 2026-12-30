/**
 * System alerts on the client: grouping and filtering of the page, the number in the header and the dashboard line.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-system-alerts
 * @aidlc-story US-admin-shell-system-alerts-page
 * @aidlc-adr ADR-admin-shell-alerts-from-health-checks
 */

/** Level of an alert, most urgent first. */
export const LEVELS = ['critical', 'warning', 'info', 'unchecked', 'ok'] as const;
export type AlertLevel = (typeof LEVELS)[number];

/** An alert as the page receives it. */
export type Alert = {
    key: string;
    level: AlertLevel;
    message: string;
    detail: string | null;
    items: string[];
    fixUrl: string | null;
    fixLabel: string | null;
};

/** What the dashboard says. */
export type AlertSummary = {
    critical: number;
    warning: number;
    info: number;
    ok: number;
    named: string[];
    url: string;
};

/** Filters of the page; "to review" holds everything between critical and passed. */
export const FILTERS = ['all', 'critical', 'warning', 'ok'] as const;
export type AlertFilter = (typeof FILTERS)[number];

/** Whether `filter` shows alerts of `level`. */
export function shows(filter: AlertFilter, level: AlertLevel): boolean {
    if (filter === 'all') {
        return true;
    }
    return filter === 'warning' ? level !== 'critical' && level !== 'ok' : filter === level;
}

/** The alerts `filter` shows by level, most urgent first, without empty levels. */
export function grouped(alerts: Alert[], filter: AlertFilter): { level: AlertLevel; alerts: Alert[] }[] {
    return LEVELS.filter((level) => shows(filter, level))
        .map((level) => ({ level, alerts: alerts.filter((alert) => alert.level === level) }))
        .filter((group) => group.alerts.length > 0);
}

/** The number in the header: nothing for none, `99+` above 99, `?` when nobody counted lately. */
export function countBadge(count: number | null): string | null {
    if (count === null) {
        return '?';
    }
    if (count < 1) {
        return null;
    }
    return count > 99 ? '99+' : String(count);
}

/** How the dashboard line reads: something critical, something to review, or nothing to do. */
export function summaryTone(summary: AlertSummary): 'critical' | 'review' | 'ok' {
    if (summary.critical > 0) {
        return 'critical';
    }
    return summary.warning + summary.info > 0 ? 'review' : 'ok';
}
