/**
 * Geometry of the bar chart of the admin kit: how high each bar is and which of the labels fit.
 *
 * AI-DLC: unit admin-shell · story US-AUI-005
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-005
 * @aidlc-adr ADR-admin-shell-dashboard-widget-data
 */

/** A bar: its label, its height as the server sent it, and the value as people read it. */
export type Bar = { label: string; value: string; text: string };

/** The height of every bar as a share (0 to 1) of the highest; a value that is no positive number has none. */
export function barHeights(bars: readonly Bar[]): number[] {
    const values = bars.map(({ value }) => {
        const number = Number(value);
        return Number.isFinite(number) && number > 0 ? number : 0;
    });
    const highest = Math.max(0, ...values);
    return values.map((value) => (highest > 0 ? value / highest : 0));
}

/** The highest bar, for the line at the top of the chart; none when there is nothing to show. */
export function highestBar(bars: readonly Bar[]): Bar | null {
    const at = barHeights(bars).indexOf(1);
    return bars[at] ?? null;
}

/** Whether bar `index` of `count` shows its label: at most `room` do, evenly spread, the last one always. */
export function showsLabel(index: number, count: number, room: number): boolean {
    const step = Math.max(1, Math.ceil(count / Math.max(1, room)));
    return (count - 1 - index) % step === 0;
}

/** The part of a day (`2026-12-27` → `12-27`) that changes along the axis; a month stays as it is. */
export function axisLabel(label: string): string {
    return label.length === 10 ? label.slice(5) : label;
}
