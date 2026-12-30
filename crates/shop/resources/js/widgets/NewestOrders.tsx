/**
 * Dashboard widget `shop::NewestOrders`: the ten newest orders.
 *
 * AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-dashboard-store-scope
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { Link } from '@inertiajs/react';
import { Badge, Card } from '@gp247-core/components/Card';
import { WidgetFigures, type WidgetProps } from '@gp247-core/components/WidgetFigures';
import { useT } from '@gp247-core/lib/i18n';
import { statusName } from '../order/history';
import { orderTone } from '../order/steps';
import { PlainTable, useAdminUrl, type Column } from '../report/figures';

type Order = {
    id: string;
    name: string;
    email: string | null;
    address: string;
    total: string;
    status: number;
    createdAt: string;
};

type Figures = { orders: Order[]; statuses: [number, string][]; email: boolean };

/** The list. */
export default function NewestOrders({ widget }: WidgetProps) {
    const t = useT();
    return (
        <Card title={t('admin.dashboard.top_order_new')} flush>
            <WidgetFigures<Figures> widget={widget}>{(figures) => <Orders {...figures} />}</WidgetFigures>
        </Card>
    );
}

/** The orders, each leading to its page. */
function Orders({ orders, statuses, email }: Figures) {
    const t = useT();
    const url = useAdminUrl();
    const columns: Column<Order>[] = [
        {
            label: t('order.id'),
            render: (order) => (
                <Link
                    href={url(`/order/detail/${order.id}`)}
                    className="font-semibold hover:underline"
                    data-testid="shop-admin-dashboard-order"
                >
                    {order.id}
                </Link>
            ),
        },
        {
            label: t('order.customer'),
            render: (order) => (
                <>
                    {order.name}
                    {order.address ? (
                        <span className="block text-xs text-gray-500 dark:text-gray-400">{order.address}</span>
                    ) : null}
                </>
            ),
        },
        ...(email ? [{ label: t('order.email'), render: (order: Order) => order.email ?? '' }] : []),
        { label: t('order.total'), render: (order) => order.total, right: true },
        {
            label: t('admin.order.status'),
            render: (order) => <Badge tone={orderTone(order.status)}>{statusName(statuses, order.status)}</Badge>,
        },
        { label: t('admin.order.created_at'), render: (order) => order.createdAt },
    ];
    return (
        <PlainTable
            columns={columns}
            rows={orders}
            rowKey={(order) => order.id}
            testId="shop-admin-dashboard-newest-orders"
        />
    );
}
