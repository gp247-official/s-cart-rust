/**
 * Shipping panel of an order (S-Cart PHP `OrderShipmentPanel`): shipments with their timeline, the booking form
 * prefilled from the order, and the cancel / label / sync actions the carrier supports. Standalone on
 * `order/shipment/{id}` until the order screen embeds it (`base` = that path).
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
 * @aidlc-unit shop-shipping
 * @aidlc-story US-shop-shipping-shipment-lifecycle
 * @aidlc-story US-shop-shipping-cod
 * @aidlc-story US-shop-shipping-tracking-webhook
 * @aidlc-adr ADR-shop-shipping-shipment-tracking-channels
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Badge, Card, EmptyState } from '@gp247-core/components/Card';
import { shipmentTone } from '../order/steps';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { FormField, Input, Select, Textarea } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { useCan } from '@gp247-core/lib/can';
import { useReturnFocus } from '@gp247-core/lib/focus';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import {
    bookableCarriers,
    canBookShipment,
    isActive,
    type BookingInput,
    type CarrierChoice,
    type ShipmentView,
} from './types';

export type OrderShipmentPanelProps = {
    base: string;
    order: { id: string; currency: string; shippingStatus: number; locked: boolean };
    shipments: ShipmentView[];
    carriers: CarrierChoice[];
    defaults: BookingInput;
    /** Whether the booking form is open, when the screen around the panel decides it. */
    booking?: boolean;
    onBooking?: (open: boolean) => void;
};

const TEST = 'shop-shipping-order-shipment';

/** The panel. */
export function OrderShipmentPanel(props: OrderShipmentPanelProps) {
    const { base, order, shipments, carriers, defaults } = props;
    const t = useT();
    const [opened, setOpened] = useState(false);
    const booking = props.booking ?? opened;
    const setBooking = props.onBooking ?? setOpened;
    const button = useReturnFocus(booking);
    const canWrite = useCan('POST', `${base}/create`);
    const canRead = useCan('GET', `${base}/document/label`);
    const bookable = bookableCarriers(carriers);
    const canBook = canWrite && canBookShipment({ order, shipments, carriers });
    return (
        <div className="space-y-6" data-testid={TEST}>
            <Card
                title={t('admin.shipment.title')}
                testId={`${TEST}-list`}
                actions={
                    canBook && !booking ? (
                        <Button
                            ref={button}
                            variant="secondary"
                            size="sm"
                            onClick={() => setBooking(true)}
                            testId={`${TEST}-open`}
                        >
                            <Icon name="truck" className="size-4" />
                            {t('admin.shipment.create')}
                        </Button>
                    ) : null
                }
            >
                {shipments.length === 0 ? (
                    <EmptyState message={t('admin.shipment.none')} testId={`${TEST}-empty`} />
                ) : (
                    <ul className="space-y-4">
                        {shipments.map((shipment) => (
                            <ShipmentRow
                                key={shipment.id}
                                base={base}
                                shipment={shipment}
                                carrier={carriers.find((c) => c.id === shipment.plugin_key) ?? null}
                                canWrite={canWrite && !order.locked}
                                canRead={canRead}
                            />
                        ))}
                    </ul>
                )}
            </Card>
            {order.locked ? (
                <p className="text-sm text-gray-600 dark:text-gray-300" data-testid={`${TEST}-locked`}>
                    {t('admin.shipment.order_locked')}
                </p>
            ) : canBook && booking ? (
                <BookingForm
                    // WHY the key: the form takes its recipient and COD amount once, when it is first drawn.
                    key={JSON.stringify(defaults)}
                    base={base}
                    carriers={bookable}
                    defaults={defaults}
                    currency={order.currency}
                    onClose={() => setBooking(false)}
                />
            ) : null}
        </div>
    );
}

type RowProps = {
    base: string;
    shipment: ShipmentView;
    carrier: CarrierChoice | null;
    canWrite: boolean;
    canRead: boolean;
};

/** One shipment with its actions and timeline. */
function ShipmentRow({ base, shipment, carrier, canWrite, canRead }: RowProps) {
    const t = useT();
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const caps = carrier?.capabilities;
    const live = isActive(shipment);
    const post = (action: 'cancel' | 'sync') =>
        router.post(
            `${base}/${action}`,
            { shipment: shipment.id },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => {
                    setBusy(false);
                    setConfirming(false);
                },
            },
        );
    const testId = `${TEST}-item-${shipment.id}`;
    return (
        <li
            className="rounded border border-gray-200 p-3 dark:border-gray-700"
            data-testid={testId}
            data-status={shipment.status}
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-sm">
                    <strong>{shipment.plugin_key}</strong> · {t('admin.shipment.tracking_number')}:{' '}
                    {shipment.tracking_url ? (
                        <a
                            href={shipment.tracking_url}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="underline"
                            data-testid={`${testId}-tracking`}
                        >
                            {shipment.tracking_number}
                        </a>
                    ) : (
                        <span data-testid={`${testId}-tracking`}>{shipment.tracking_number}</span>
                    )}{' '}
                    <Badge tone={shipmentTone(shipment.status)} testId={`${testId}-status`}>
                        {t(`admin.shipment.status_${shipment.status}`)}
                    </Badge>
                </div>
                {live && (canWrite || canRead) ? (
                    <div className="flex gap-2">
                        {canRead && caps?.documents ? (
                            <a
                                className="text-sm underline"
                                href={`${base}/document/label?shipment=${encodeURIComponent(shipment.id)}`}
                                data-testid={`${testId}-label`}
                            >
                                {t('admin.shipment.label')}
                            </a>
                        ) : null}
                        {canWrite && caps?.tracking ? (
                            <Button
                                variant="secondary"
                                size="sm"
                                busy={busy}
                                onClick={() => post('sync')}
                                testId={`${testId}-sync`}
                            >
                                {t('admin.shipment.sync')}
                            </Button>
                        ) : null}
                        {canWrite && caps?.cancel ? (
                            <Button
                                variant="danger"
                                size="sm"
                                onClick={() => setConfirming(true)}
                                testId={`${testId}-cancel`}
                            >
                                {t('admin.shipment.cancel')}
                            </Button>
                        ) : null}
                    </div>
                ) : null}
            </div>
            {shipment.timeline.length > 0 ? (
                <ol
                    className="mt-2 space-y-1 text-xs text-gray-600 dark:text-gray-300"
                    data-testid={`${testId}-timeline`}
                >
                    {shipment.timeline.map((entry, index) => (
                        <li key={index}>
                            {entry.occurred_at} ·{' '}
                            {entry.status ? t(`admin.shipment.status_${entry.status}`) : entry.provider_status}
                            {entry.message ? ` · ${entry.message}` : ''}
                        </li>
                    ))}
                </ol>
            ) : null}
            <ConfirmDialog
                open={confirming}
                message={t('admin.shipment.cancel_confirm')}
                confirmLabel={t('admin.shipment.cancel')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() => !busy && post('cancel')}
                onCancel={() => setConfirming(false)}
                testId={`${testId}-cancel-dialog`}
            />
        </li>
    );
}

/** Keys of the booking form holding text. */
type TextKey = { [K in keyof BookingInput]: BookingInput[K] extends string ? K : never }[keyof BookingInput];

type BookingProps = {
    base: string;
    carriers: CarrierChoice[];
    defaults: BookingInput;
    currency: string;
    onClose: () => void;
};

/** The booking form. */
function BookingForm({ base, carriers, defaults, currency, onClose }: BookingProps) {
    const t = useT();
    const form = useRef<HTMLFormElement>(null);
    // WHY: the button that opened the form may be far up the page; the first field takes the keyboard and comes into view.
    useEffect(() => form.current?.querySelector('select')?.focus(), []);
    const page = usePage<{ errors: FieldErrors }>();
    const errors = page.props.errors ?? {};
    const start = carriers.some((c) => c.id === defaults.plugin_key)
        ? defaults
        : { ...defaults, plugin_key: carriers[0].id };
    const data = useForm<BookingInput>({
        ...start,
        declared_value: String(start.declared_value),
        cod_amount: String(start.cod_amount),
    });
    const carrier = carriers.find((c) => c.id === data.data.plugin_key) ?? carriers[0];
    // WHY: the form helper types each key separately; the panel only ever sets a key to a value of its own type.
    const set = <K extends keyof BookingInput>(key: K, value: BookingInput[K]) =>
        data.setData((current) => ({ ...current, [key]: value }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        data.post(`${base}/create`, { preserveScroll: true, onSuccess: onClose });
    };
    const text = (key: TextKey, label: string, required = false) => (
        <FormField id={`ship-${key}`} label={label} error={errors[key]} testId={`${TEST}-${key}`}>
            <Input
                id={`ship-${key}`}
                value={data.data[key]}
                required={required}
                invalid={Boolean(errors[key])}
                testId={`${TEST}-${key}`}
                onChange={(value) => set(key, value)}
            />
        </FormField>
    );
    const number = (key: 'weight_grams' | 'length_cm' | 'width_cm' | 'height_cm', label: string) => (
        <FormField id={`ship-${key}`} label={label} error={errors[key]} testId={`${TEST}-${key}`}>
            <Input
                id={`ship-${key}`}
                type="number"
                min={0}
                value={String(data.data[key])}
                invalid={Boolean(errors[key])}
                testId={`${TEST}-${key}`}
                onChange={(value) => set(key, Number(value) || 0)}
            />
        </FormField>
    );
    return (
        <Card title={t('admin.shipment.create_title')} testId={`${TEST}-form`}>
            <form ref={form} onSubmit={submit} noValidate className="grid gap-4 md:grid-cols-2">
                <FormField
                    id="ship-provider"
                    label={t('admin.shipment.provider')}
                    error={errors.plugin_key}
                    testId={`${TEST}-provider`}
                >
                    <Select
                        id="ship-provider"
                        value={data.data.plugin_key}
                        options={carriers.map((c) => ({ value: c.id, label: c.id }))}
                        invalid={Boolean(errors.plugin_key)}
                        testId={`${TEST}-provider`}
                        onChange={(value) => set('plugin_key', value)}
                    />
                </FormField>
                {text('service_code', t('admin.shipment.service'))}
                {text('name', t('admin.shipment.recipient'), true)}
                {text('phone', t('customer.phone'), true)}
                {text('province', t('customer.city'), true)}
                {text('ward', t('customer.ward'))}
                {text('district', t('customer.district'))}
                {text('address', t('customer.address1'), true)}
                {text('address2', t('customer.address2'))}
                {number('weight_grams', t('admin.shipment.weight'))}
                {number('length_cm', t('admin.shipment.length'))}
                {number('width_cm', t('admin.shipment.width'))}
                {number('height_cm', t('admin.shipment.height'))}
                {text('declared_value', `${t('admin.shipment.declared_value')} (${currency})`, true)}
                {text('cod_amount', `${t('admin.shipment.cod_amount')} (${currency})`, true)}
                {carrier.fields.map((field) => (
                    <FormField
                        key={field.name}
                        id={`ship-extra-${field.name}`}
                        label={field.label}
                        error={errors[`extra.${field.name}`]}
                        testId={`${TEST}-extra-${field.name}`}
                    >
                        {field.type === 'select' ? (
                            <Select
                                id={`ship-extra-${field.name}`}
                                value={data.data.extra[field.name] ?? ''}
                                options={[{ value: '', label: '' }, ...field.options]}
                                testId={`${TEST}-extra-${field.name}`}
                                onChange={(value) => set('extra', { ...data.data.extra, [field.name]: value })}
                            />
                        ) : (
                            <Input
                                id={`ship-extra-${field.name}`}
                                value={data.data.extra[field.name] ?? ''}
                                maxLength={field.max}
                                testId={`${TEST}-extra-${field.name}`}
                                onChange={(value) => set('extra', { ...data.data.extra, [field.name]: value })}
                            />
                        )}
                    </FormField>
                ))}
                <div className="md:col-span-2">
                    <FormField
                        id="ship-note"
                        label={t('admin.shipment.note')}
                        error={errors.note}
                        testId={`${TEST}-note`}
                    >
                        <Textarea
                            id="ship-note"
                            value={data.data.note}
                            maxLength={500}
                            testId={`${TEST}-note`}
                            onChange={(value) => set('note', value)}
                        />
                    </FormField>
                </div>
                <div className="flex flex-wrap gap-2 md:col-span-2">
                    <Button type="submit" busy={data.processing} testId={`${TEST}-submit`}>
                        {t('admin.shipment.create')}
                    </Button>
                    <Button variant="ghost" onClick={onClose} testId={`${TEST}-close`}>
                        {t('action.confirm_cancel')}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
