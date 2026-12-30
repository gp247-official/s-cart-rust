/**
 * Pieces shared by the dashboard blocks and the report screen: a number with its name, the two charts and a plain table.
 *
 * AI-DLC: unit shop-admin · story US-SADM-006
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-006
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { BarChart } from '@gp247-core/components/BarChart';
import { Card, EmptyState } from '@gp247-core/components/Card';
import type { Bar } from '@gp247-core/lib/chart';
import { useT } from '@gp247-core/lib/i18n';
import { adminUrl, type AdminSharedProps } from '@gp247-core/lib/types';

/** A number, its name and the list behind it. */
export type Tile = { label: string; value: number; path: string };

/** The address of `path` in the admin area. */
export function useAdminUrl(): (path: string) => string {
    const { app } = usePage<AdminSharedProps>().props;
    return (path) => adminUrl(path, app.adminPrefix);
}

/** A number with its name; it leads to the list behind it unless `plain`. */
export function FigureCard({ tile, plain = false, testId }: { tile: Tile; plain?: boolean; testId: string }) {
    const t = useT();
    const url = useAdminUrl();
    const { locale } = usePage<AdminSharedProps>().props;
    const body = (
        <>
            <span className="block text-sm text-gray-500 dark:text-gray-400">{t(tile.label)}</span>
            <span className="mt-1 block text-2xl font-semibold text-gray-900 dark:text-gray-100">
                {tile.value.toLocaleString(locale)}
            </span>
        </>
    );
    const look = 'block rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800';
    return plain ? (
        <div className={look} data-testid={testId}>
            {body}
        </div>
    ) : (
        <Link
            href={url(tile.path)}
            className={`${look} hover:ring-2 hover:ring-brand-400 focus-visible:ring-2 focus-visible:ring-brand-500`}
            data-testid={testId}
        >
            {body}
        </Link>
    );
}

/** Orders by the day they were placed. */
export function OrdersByDayCard({ children }: { children: ReactNode }) {
    const t = useT();
    return (
        <Card title={t('admin.report.orders_by_day')} hint={t('admin.report.orders_by_day_note')}>
            {children}
        </Card>
    );
}

/** Value of the orders by the month they were placed. */
export function ValueByMonthCard({ children }: { children: ReactNode }) {
    const t = useT();
    return (
        <Card title={t('admin.report.value_by_month')} hint={t('admin.report.value_by_month_note')}>
            {children}
        </Card>
    );
}

/** The bars of the orders by day. */
export function OrdersByDayChart({ bars }: { bars: Bar[] }) {
    const t = useT();
    return <BarChart bars={bars} title={t('admin.report.orders_by_day')} testId="shop-admin-report-orders-by-day" />;
}

/** The bars of the value by month. */
export function ValueByMonthChart({ bars }: { bars: Bar[] }) {
    const t = useT();
    return <BarChart bars={bars} title={t('admin.report.value_by_month')} testId="shop-admin-report-value-by-month" />;
}

/** A column of a plain table. */
export type Column<T> = { label: string; render: (row: T) => ReactNode; right?: boolean };

type PlainTableProps<T> = { columns: Column<T>[]; rows: T[]; rowKey: (row: T) => string; testId: string };

/** A short table without sorting or pages. */
export function PlainTable<T>({ columns, rows, rowKey, testId }: PlainTableProps<T>) {
    const t = useT();
    if (rows.length === 0) {
        return <EmptyState message={t('admin.no_records')} testId={`${testId}-empty`} />;
    }
    return (
        <div className="overflow-x-auto">
            <table className="stack-table" data-testid={testId}>
                <thead>
                    <tr>
                        {columns.map((column) => (
                            <th key={column.label} scope="col" className={column.right ? 'end' : undefined}>
                                {column.label}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row) => (
                        <tr key={rowKey(row)} className="hover:bg-gray-50 dark:hover:bg-gray-700/40">
                            {columns.map((column, index) => (
                                <td
                                    key={column.label}
                                    className={column.right ? 'end' : undefined}
                                    data-label={index === 0 ? undefined : column.label}
                                >
                                    {column.render(row)}
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
