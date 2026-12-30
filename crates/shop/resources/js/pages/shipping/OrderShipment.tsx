/**
 * Shipping of one order (`shop::shipping/OrderShipment`): the shipping panel on a page of its own until the order
 * detail screen embeds `OrderShipmentPanel`.
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
 * @aidlc-unit shop-shipping
 * @aidlc-story US-shop-shipping-shipment-lifecycle
 */

import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { OrderShipmentPanel, type OrderShipmentPanelProps } from '../../shipping/OrderShipmentPanel';

/** Shipping of an order. */
export default function OrderShipmentPage(props: Omit<OrderShipmentPanelProps, 'base'>) {
    return (
        <AdminLayout titleKey="admin.shipment.open_page">
            <OrderShipmentPanel base={window.location.pathname.replace(/\/$/, '')} {...props} />
        </AdminLayout>
    );
}
