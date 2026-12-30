/**
 * Bar chart of the admin kit, drawn as SVG. The picture is for the eye; the same values are in a table for screen readers.
 *
 * AI-DLC: unit admin-shell · story US-AUI-005
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-005
 * @aidlc-adr ADR-admin-shell-dashboard-widget-data
 */

import { axisLabel, barHeights, highestBar, showsLabel, type Bar } from '../lib/chart';

/** Labels that fit side by side, also in a narrow column. */
const LABELS = 6;

type BarChartProps = {
    bars: Bar[];
    /** What the bars show; the caption of the table. */
    title: string;
    /** Color of the bars, as a Tailwind text color. */
    color?: string;
    testId: string;
};

/** The chart. */
export function BarChart({ bars, title, color = 'text-brand-500', testId }: BarChartProps) {
    const heights = barHeights(bars);
    const highest = highestBar(bars);
    const slot = 100 / Math.max(1, bars.length);
    // WHY the texts are outside the picture: it stretches with the column, and they would stretch with it.
    return (
        <div className="relative" data-testid={testId}>
            <div className="text-xs text-gray-500 dark:text-gray-400" aria-hidden="true">
                <p className="h-5">{highest?.text}</p>
                <svg
                    viewBox="0 0 100 100"
                    preserveAspectRatio="none"
                    className={`h-40 w-full border-y border-dashed border-gray-200 border-b-gray-300 dark:border-gray-700 ${color}`}
                >
                    {bars.map((bar, index) => {
                        const height = (heights[index] ?? 0) * 100;
                        return (
                            <g key={bar.label}>
                                <rect
                                    x={slot * (index + 0.15)}
                                    y={100 - height}
                                    width={slot * 0.7}
                                    height={height}
                                    fill="currentColor"
                                />
                                {/* The whole column answers to the pointer, so that a low bar can be read too. */}
                                <rect x={slot * index} y="0" width={slot} height="100" fill="transparent">
                                    <title>{`${bar.label}: ${bar.text}`}</title>
                                </rect>
                            </g>
                        );
                    })}
                </svg>
                <div className="relative mt-1 h-5">
                    {bars.map((bar, index) =>
                        showsLabel(index, bars.length, LABELS) ? (
                            <span
                                key={bar.label}
                                className={`absolute whitespace-nowrap ${index === bars.length - 1 ? 'right-0' : '-translate-x-1/2'}`}
                                style={index === bars.length - 1 ? undefined : { left: `${slot * (index + 0.5)}%` }}
                            >
                                {axisLabel(bar.label)}
                            </span>
                        ) : null,
                    )}
                </div>
            </div>
            {/* WHY a box around it: a table ignores the size that hides it, and would make the page longer. */}
            <div className="sr-only">
                <table>
                    <caption>{title}</caption>
                    <tbody>
                        {bars.map((bar) => (
                            <tr key={bar.label}>
                                <th scope="row">{bar.label}</th>
                                <td>{bar.text}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        </div>
    );
}
