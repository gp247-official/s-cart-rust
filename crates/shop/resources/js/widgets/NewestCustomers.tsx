/**
 * Dashboard widget `shop::NewestCustomers`: the ten newest customers.
 *
 * AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-dashboard-store-scope
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { Link } from '@inertiajs/react';
import { Card } from '@gp247-core/components/Card';
import { WidgetFigures, type WidgetProps } from '@gp247-core/components/WidgetFigures';
import { useT } from '@gp247-core/lib/i18n';
import { PlainTable, useAdminUrl, type Column } from '../report/figures';

type Customer = { id: string; name: string; email: string | null; address: string; createdAt: string };

type Figures = { customers: Customer[]; email: boolean };

/** The list. */
export default function NewestCustomers({ widget }: WidgetProps) {
    const t = useT();
    return (
        <Card title={t('admin.dashboard.top_customer_new')} flush>
            <WidgetFigures<Figures> widget={widget}>{(figures) => <Customers {...figures} />}</WidgetFigures>
        </Card>
    );
}

/** The customers, each leading to its form. */
function Customers({ customers, email }: Figures) {
    const t = useT();
    const url = useAdminUrl();
    const columns: Column<Customer>[] = [
        {
            label: t('order.customer'),
            render: (customer) => (
                <Link
                    href={url(`/customer/edit/${customer.id}`)}
                    className="font-semibold hover:underline"
                    data-testid="shop-admin-dashboard-customer"
                >
                    {customer.name || customer.id}
                </Link>
            ),
        },
        ...(email ? [{ label: t('order.email'), render: (customer: Customer) => customer.email ?? '' }] : []),
        { label: t('admin.report.address'), render: (customer) => customer.address },
        { label: t('admin.created_at'), render: (customer) => customer.createdAt },
    ];
    return (
        <PlainTable
            columns={columns}
            rows={customers}
            rowKey={(customer) => customer.id}
            testId="shop-admin-dashboard-newest-customers"
        />
    );
}
