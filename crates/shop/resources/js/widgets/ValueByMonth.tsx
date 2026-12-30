/**
 * Dashboard widget `shop::ValueByMonth`: value of the orders placed in each of the last 13 months.
 *
 * AI-DLC: unit shop-admin · story US-SADM-revenue-semantics
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-revenue-semantics
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { WidgetFigures, type WidgetProps } from '@gp247-core/components/WidgetFigures';
import type { Bar } from '@gp247-core/lib/chart';
import { ValueByMonthCard, ValueByMonthChart } from '../report/figures';

/** The chart. */
export default function ValueByMonth({ widget }: WidgetProps) {
    return (
        <ValueByMonthCard>
            <WidgetFigures<Bar[]> widget={widget}>{(bars) => <ValueByMonthChart bars={bars} />}</WidgetFigures>
        </ValueByMonthCard>
    );
}
