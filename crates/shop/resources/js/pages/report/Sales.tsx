/**
 * Report screen (`shop::report/Sales`, US-SADM-006): totals, the charts of the dashboard, the completed orders by currency and the best sellers.
 *
 * AI-DLC: unit shop-admin · story US-SADM-006
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-006
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { Card } from '@gp247-core/components/Card';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import type { Bar } from '@gp247-core/lib/chart';
import { useT } from '@gp247-core/lib/i18n';
import {
    FigureCard,
    OrdersByDayCard,
    OrdersByDayChart,
    PlainTable,
    ValueByMonthCard,
    ValueByMonthChart,
    type Tile,
} from '../../report/figures';

type SalesProps = {
    tiles: Tile[];
    ordersByDay: Bar[];
    valueByMonth: Bar[];
    completed: { currency: string; total: string; orders: number }[];
    bestSellers: { id: string; sku: string; name: string; sold: string }[];
};

/** Report page. */
export default function SalesPage({ tiles, ordersByDay, valueByMonth, completed, bestSellers }: SalesProps) {
    const t = useT();
    return (
        <AdminLayout titleKey="admin.report.title">
            <div className="space-y-6" data-testid="shop-admin-report-page">
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
                    {tiles.map((tile) => (
                        <FigureCard key={tile.label} tile={tile} plain testId="shop-admin-report-tile" />
                    ))}
                </div>
                <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
                    <OrdersByDayCard>
                        <OrdersByDayChart bars={ordersByDay} />
                    </OrdersByDayCard>
                    <ValueByMonthCard>
                        <ValueByMonthChart bars={valueByMonth} />
                    </ValueByMonthCard>
                    <Card title={t('admin.report.completed')} hint={t('admin.report.completed_note')}>
                        <PlainTable
                            columns={[
                                { label: t('admin.report.currency'), render: (row) => row.currency },
                                { label: t('admin.report.orders'), render: (row) => row.orders, right: true },
                                { label: t('order.total'), render: (row) => row.total, right: true },
                            ]}
                            rows={completed}
                            rowKey={(row) => row.currency}
                            testId="shop-admin-report-completed"
                        />
                    </Card>
                    <Card title={t('admin.report.best_sellers')} hint={t('admin.report.best_sellers_note')}>
                        <PlainTable
                            columns={[
                                { label: t('product.sku'), render: (row) => row.sku },
                                { label: t('product.name'), render: (row) => row.name },
                                { label: t('product.sold'), render: (row) => row.sold, right: true },
                            ]}
                            rows={bestSellers}
                            rowKey={(row) => row.id}
                            testId="shop-admin-report-best-sellers"
                        />
                    </Card>
                </div>
            </div>
        </AdminLayout>
    );
}
