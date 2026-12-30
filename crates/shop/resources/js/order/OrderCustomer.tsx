/**
 * Who ordered and where the goods go: read as a short card, changed in place (contact, address, note and methods).
 *
 * AI-DLC: unit shop-admin · story US-shop-admin-order-next-steps
 * @aidlc-unit shop-admin
 * @aidlc-story US-shop-admin-order-next-steps
 * @aidlc-story US-SADM-003
 * @aidlc-story US-SADM-order-audit-trail
 * @aidlc-story US-SADM-address-city-district
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { useEffect, useRef, useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { FormField, Input } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { useReturnFocus } from '@gp247-core/lib/focus';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { contactFields } from './EditBlocks';
import { fieldLabel } from './history';
import { OrderAddress, type AddressBlock } from './OrderAddress';
import { MethodField, type OrderFormInfo } from './OrderForm';
import { usePost } from './usePost';

const TEST = 'shop-admin-order';

type Props = {
    base: string;
    /** `first_name`, `last_name`, `phone`, `company`, `comment`, `payment_method`, `shipping_method`. */
    header: Record<string, string>;
    /** Email of the customer, when the shop asks for one. It cannot be changed, as in S-Cart. */
    email: string | null;
    /** The address in one line. */
    addressLine: string;
    form: OrderFormInfo;
    address: AddressBlock;
    errors: FieldErrors;
    editable: boolean;
};

/** The customer card. */
export function OrderCustomer(props: Props) {
    const { header, address, editable } = props;
    const t = useT();
    const [editing, setEditing] = useState(false);
    const button = useReturnFocus(editing);
    return (
        <Card
            title={t('order.customer')}
            testId={`${TEST}-customer`}
            actions={
                editable && !editing ? (
                    <Button
                        ref={button}
                        variant="secondary"
                        size="sm"
                        aria-label={`${t('action.edit')}: ${t('order.customer')}`}
                        onClick={() => setEditing(true)}
                        testId={`${TEST}-customer-edit`}
                    >
                        <Icon name="edit" className="size-4" />
                        {t('action.edit')}
                    </Button>
                ) : null
            }
        >
            {editable && editing ? (
                <CustomerForm
                    key={JSON.stringify([header, address.values])}
                    {...props}
                    onClose={() => setEditing(false)}
                />
            ) : (
                <CustomerView {...props} />
            )}
        </Card>
    );
}

/** The card as it reads. */
function CustomerView({ header, email, addressLine }: Props) {
    const t = useT();
    const link = 'text-brand-700 hover:underline dark:text-brand-300 wrap-anywhere';
    const rows: [string, string][] = [
        ['comment', header.comment ?? ''],
        ['payment_method', header.payment_method ?? ''],
        ['shipping_method', header.shipping_method ?? ''],
    ];
    return (
        <div className="space-y-3 text-sm">
            <div className="space-y-0.5">
                <p className="text-base font-semibold">
                    {[header.first_name, header.last_name].filter(Boolean).join(' ')}
                </p>
                {header.company ? <p>{header.company}</p> : null}
                {header.phone ? (
                    <p>
                        <a href={`tel:${header.phone.replace(/[^\d+]/g, '')}`} className={link}>
                            {header.phone}
                        </a>
                    </p>
                ) : null}
                {email ? (
                    <p>
                        <a href={`mailto:${encodeURIComponent(email).replace('%40', '@')}`} className={link}>
                            {email}
                        </a>
                    </p>
                ) : null}
            </div>
            <p className="wrap-anywhere" data-testid={`${TEST}-address`}>
                {addressLine}
            </p>
            <dl className="space-y-2 border-t border-gray-200 pt-3 dark:border-gray-700">
                {rows
                    .filter(([, value]) => value !== '')
                    .map(([name, value]) => (
                        <div key={name}>
                            <dt className="text-gray-500 dark:text-gray-400">{t(fieldLabel(name))}</dt>
                            <dd className="wrap-anywhere">{value}</dd>
                        </div>
                    ))}
            </dl>
        </div>
    );
}

/** The card while it is changed; it closes once the order is saved. */
function CustomerForm({ base, header, form, address: block, errors, onClose }: Props & { onClose: () => void }) {
    const t = useT();
    const [values, setValues] = useState(header);
    const [address, setAddress] = useState(block.values);
    const { busy, post } = usePost();
    const area = `${TEST}-edit`;
    const first = useRef<HTMLDivElement>(null);
    // WHY: the button that opened the form is gone, and the focus with it.
    useEffect(() => first.current?.querySelector('input')?.focus(), []);
    const set = (field: string) => (value: string) => setValues({ ...values, [field]: value });
    return (
        <div ref={first} className="space-y-3" data-testid={`${area}-header`}>
            {[...contactFields(form, header), 'comment'].map((field) => (
                <FormField
                    key={field}
                    id={`edit-${field}`}
                    label={t(fieldLabel(field))}
                    error={errors[field]}
                    testId={`${area}-${field}`}
                >
                    <Input
                        id={`edit-${field}`}
                        value={values[field] ?? ''}
                        invalid={!!errors[field]}
                        describedById={errors[field] ? `edit-${field}-error` : undefined}
                        onChange={set(field)}
                        testId={`${area}-${field}`}
                    />
                </FormField>
            ))}
            <OrderAddress block={block} values={address} onChange={setAddress} errors={errors} testArea={area} />
            <MethodField
                name="payment_method"
                methods={form.paymentMethods}
                stored={header.payment_method ?? ''}
                value={values.payment_method ?? ''}
                error={errors.payment_method}
                onChange={set('payment_method')}
                testId={`${area}-payment-method`}
            />
            <MethodField
                name="shipping_method"
                methods={form.shippingMethods}
                stored={header.shipping_method ?? ''}
                value={values.shipping_method ?? ''}
                error={errors.shipping_method}
                onChange={set('shipping_method')}
                testId={`${area}-shipping-method`}
            />
            <div className="flex flex-wrap gap-2 pt-1">
                <Button
                    busy={busy}
                    onClick={() => post(`${base}/info`, { values: { ...values, ...address } }, { onSuccess: onClose })}
                    testId={`${area}-header-save`}
                >
                    {t('action.save')}
                </Button>
                <Button variant="ghost" disabled={busy} onClick={onClose} testId={`${area}-header-cancel`}>
                    {t('action.confirm_cancel')}
                </Button>
            </div>
        </div>
    );
}
