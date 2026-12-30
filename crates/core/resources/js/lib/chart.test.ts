import { describe, expect, it } from 'vitest';
import { axisLabel, barHeights, highestBar, showsLabel, type Bar } from './chart';

const bars = (...values: string[]): Bar[] => values.map((value) => ({ label: '2026-12', value, text: value }));

describe('barHeights', () => {
    it('gives the highest bar the whole height', () => {
        expect(barHeights(bars('5', '10', '0'))).toEqual([0.5, 1, 0]);
    });

    it('draws nothing for a period without a sale, or a value that is no number', () => {
        expect(barHeights(bars('0', '0'))).toEqual([0, 0]);
        expect(barHeights(bars('x', '-3', '4'))).toEqual([0, 0, 1]);
        expect(barHeights([])).toEqual([]);
    });
});

describe('highestBar', () => {
    it('names the scale of the chart', () => {
        expect(highestBar(bars('5', '10', '7'))?.text).toBe('10');
        expect(highestBar(bars('0', '0'))).toBeNull();
    });
});

describe('showsLabel', () => {
    it('spreads the labels and always shows the last', () => {
        const shown = Array.from({ length: 31 }, (_, index) => index).filter((index) => showsLabel(index, 31, 8));
        expect(shown).toEqual([2, 6, 10, 14, 18, 22, 26, 30]);
    });

    it('shows every label when they fit', () => {
        expect([0, 1, 2].every((index) => showsLabel(index, 3, 8))).toBe(true);
    });
});

describe('axisLabel', () => {
    it('leaves the year out of a day', () => {
        expect(axisLabel('2026-12-27')).toBe('12-27');
        expect(axisLabel('2026-12')).toBe('2026-12');
    });
});
