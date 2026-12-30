/**
 * Dashboard widget `shop::FigureTile`: how many orders, products or customers there are.
 *
 * AI-DLC: unit shop-admin · story US-SADM-dashboard-store-scope
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-dashboard-store-scope
 * @aidlc-adr ADR-shop-admin-report-figures
 */

import { WidgetFigures, type WidgetProps } from '@gp247-core/components/WidgetFigures';
import { FigureCard, type Tile } from '../report/figures';

/** The number. */
export default function FigureTile({ widget }: WidgetProps) {
    return (
        <WidgetFigures<Tile> widget={widget}>
            {(tile) => <FigureCard tile={tile} testId={`shop-admin-dashboard-${widget.replace('shop.', '')}`} />}
        </WidgetFigures>
    );
}
