/**
 * Shapes the shipping screens receive from the server, and the small pure helpers they share.
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
 * @aidlc-unit shop-shipping
 * @aidlc-story US-shop-shipping-shipment-lifecycle
 * @aidlc-story US-shop-shipping-origin-config
 */

/** What a carrier can do beyond quoting. */
export type Capabilities = {
    shipments: boolean;
    cancel: boolean;
    documents: boolean;
    tracking: boolean;
    webhook: boolean;
    cod: boolean;
};

/** A carrier-specific booking field. */
export type ShipmentField = {
    name: string;
    label: string;
    type: 'text' | 'select' | 'checkbox';
    required: boolean;
    max: number;
    options: { value: string; label: string }[];
};

/** A carrier the booking form offers. */
export type CarrierChoice = { id: string; capabilities: Capabilities; fields: ShipmentField[] };

/** A timeline entry. */
export type TimelineEntry = {
    status: string;
    provider_status: string;
    occurred_at: string | null;
    message: string;
    source: string;
};

/** A stored shipment with its timeline. */
export type ShipmentView = {
    id: string;
    plugin_key: string;
    service_code: string;
    tracking_number: string;
    tracking_url: string;
    status: string;
    provider_status: string;
    fee: string;
    cod_amount: string;
    currency: string;
    weight_grams: number;
    cancelled_at: string | null;
    created_at: string | null;
    timeline: TimelineEntry[];
};

/** The booking form. */
export type BookingInput = {
    plugin_key: string;
    service_code: string;
    name: string;
    phone: string;
    province: string;
    district: string;
    ward: string;
    address: string;
    address2: string;
    weight_grams: number;
    length_cm: number;
    width_cm: number;
    height_cm: number;
    declared_value: string;
    cod_amount: string;
    note: string;
    extra: Record<string, string>;
};

/** Pick-up setting keys ↔ address form fields. */
export const ORIGIN_FIELDS: [string, string][] = [
    ['shipping_origin_province', 'city'],
    ['shipping_origin_district', 'district'],
    ['shipping_origin_ward', 'ward'],
    ['shipping_origin_address', 'address1'],
];

/** Address form values of the pick-up settings (codes kept as `<field>_code`). */
export function originToBlock(values: Record<string, string>, block: Record<string, string>): Record<string, string> {
    const out: Record<string, string> = { ...block };
    for (const [key, field] of ORIGIN_FIELDS) {
        out[field] = values[key] ?? '';
    }
    return out;
}

/** Pick-up settings from the address form values (`<field>_code` travel along; the server checks them). */
export function blockToOrigin(values: Record<string, string>, block: Record<string, string>): Record<string, string> {
    const out: Record<string, string> = { ...values };
    for (const [key, field] of ORIGIN_FIELDS) {
        out[key] = block[field] ?? '';
        if (field !== 'address1' && block[`${field}_code`]) {
            out[`${field}_code`] = block[`${field}_code`];
        }
    }
    return out;
}

/** Whether a shipment still counts (not cancelled). */
export function isActive(shipment: ShipmentView): boolean {
    return shipment.status !== 'cancelled';
}

/** Capabilities shown as translation keys (`admin.shipping.cap_*`), quoting first. */
export function capabilityKeys(capabilities: Capabilities): string[] {
    const order: (keyof Capabilities)[] = ['shipments', 'cancel', 'documents', 'tracking', 'webhook', 'cod'];
    return [
        'admin.shipping.cap_rates',
        ...order.filter((key) => capabilities[key]).map((key) => `admin.shipping.cap_${key}`),
    ];
}

/** Carriers that take a booking from the shop. */
export function bookableCarriers(carriers: CarrierChoice[]): CarrierChoice[] {
    return carriers.filter((carrier) => carrier.capabilities.shipments);
}

/** Whether a shipment can be booked: the order is open, no shipment is under way, and a carrier takes bookings. */
export function canBookShipment(panel: {
    order: { locked: boolean };
    shipments: ShipmentView[];
    carriers: CarrierChoice[];
}): boolean {
    return !panel.order.locked && !panel.shipments.some(isActive) && bookableCarriers(panel.carriers).length > 0;
}
