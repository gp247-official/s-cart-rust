import { describe, expect, it } from 'vite-plus/test';

import { countBadge, grouped, summaryTone, type Alert, type AlertLevel } from './alerts';
import { overallState, parted, type ReadinessItem, type ReadinessState } from './readiness';

const alert = (key: string, level: AlertLevel): Alert => ({
    key,
    level,
    message: key,
    detail: null,
    items: [],
    fixUrl: null,
    fixLabel: null,
});

const alerts = [
    alert('a', 'ok'),
    alert('b', 'unchecked'),
    alert('c', 'critical'),
    alert('d', 'info'),
    alert('e', 'ok'),
];
const keys = (filter: Parameters<typeof grouped>[1]) =>
    grouped(alerts, filter).map((group) => [group.level, group.alerts.map(({ key }) => key).join('')]);

describe('grouped', () => {
    it('reads from the most urgent level down and skips empty ones', () => {
        expect(keys('all')).toEqual([
            ['critical', 'c'],
            ['info', 'd'],
            ['unchecked', 'b'],
            ['ok', 'ae'],
        ]);
    });

    it('counts what could not be checked as something to review, never as passed', () => {
        expect(keys('warning')).toEqual([
            ['info', 'd'],
            ['unchecked', 'b'],
        ]);
        expect(keys('ok')).toEqual([['ok', 'ae']]);
    });
});

describe('header and dashboard', () => {
    it('hides the number when there is none and caps it', () => {
        expect([0, 7, 99, 100].map(countBadge)).toEqual([null, '7', '99', '99+']);
    });

    it('tells an unknown number from none', () => {
        expect(countBadge(null)).toBe('?');
    });

    it('reads critical before anything to review', () => {
        const summary = { critical: 0, warning: 0, info: 0, ok: 9, named: [], url: '' };
        expect(summaryTone(summary)).toBe('ok');
        expect(summaryTone({ ...summary, info: 1 })).toBe('review');
        expect(summaryTone({ ...summary, warning: 3, critical: 1 })).toBe('critical');
    });
});

describe('readiness', () => {
    const item = (key: string, state: ReadinessState): ReadinessItem => ({
        key,
        state,
        message: key,
        fix_url: null,
        fix_label: null,
    });

    it('is as good as its worst condition', () => {
        expect(overallState([])).toBe('ok');
        expect(overallState([item('a', 'ok'), item('b', 'warning')])).toBe('warning');
        expect(overallState([item('a', 'warning'), item('b', 'error')])).toBe('error');
    });

    it('parts what is missing from what is in place', () => {
        const { missing, met } = parted([item('a', 'ok'), item('b', 'error'), item('c', 'ok')]);
        expect([missing.map(({ key }) => key), met.map(({ key }) => key)]).toEqual([['b'], ['a', 'c']]);
    });
});
