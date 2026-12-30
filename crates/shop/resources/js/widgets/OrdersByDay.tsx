/**
 * Dashboard widget `shop::OrdersByDay`: orders placed on each day of the last month.
 *
 * AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-revenue-semantics
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { WidgetFigures, type WidgetProps } from '@gp247-core/components/WidgetFigures';
import type { Bar } from '@gp247-core/lib/chart';
import { OrdersByDayCard, OrdersByDayChart } from '../report/figures';

/** The chart. */
export default function OrdersByDay({ widget }: WidgetProps) {
    return (
        <OrdersByDayCard>
            <WidgetFigures<Bar[]> widget={widget}>{(bars) => <OrdersByDayChart bars={bars} />}</WidgetFigures>
        </OrdersByDayCard>
    );
}
