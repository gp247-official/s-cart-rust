/**
 * Create an order (`shop::order/OrderCreate`, US-SADM-003): store (root administrator of a multi-store site), status,
 * currency, customer, address, methods, lines with their options and the stock warning, shipping, discount and money
 * already received. The server checks everything again (address rules, stock, discount at most the goods).
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-story US-SADM-order-create-line-normalization
 * @aidlc-story US-SADM-order-create-stock-feedback
 * @aidlc-story US-SADM-order-item-attribute-select
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-story US-SADM-address-city-district
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { CustomerPicker, type CustomerInfo } from '../../order/CustomerPicker';
import { fieldLabel } from '../../order/history';
import { LineEditor } from '../../order/LineEditor';
import { EMPTY_LINE, overStock, postedIndex, type DraftLine } from '../../order/lines';
import { OrderAddress, type AddressBlock } from '../../order/OrderAddress';
import { MethodField, type OrderFormInfo } from '../../order/OrderForm';
import { usePost } from '../../order/usePost';

type Props = {
    statuses: [number, string][];
    currencies: { code: string; rate: string; base: boolean }[];
    stores: { value: string; label: string }[] | null;
    storeId: string;
    /** One-time token: posting the form again answers the order already created. */
    token: string;
    form: OrderFormInfo;
    address: AddressBlock;
};

const TEST = 'shop-admin-order-create';
/** Address fields a customer's record fills. */
const ADDRESS = ['country', 'postcode', 'city', 'district', 'ward', 'address1', 'address2', 'address3'];

/** Contact and address values of a customer (`null` reads as empty; address codes are matched again by the server). */
export function fromCustomer(info: CustomerInfo, address: Record<string, string>) {
    const contact: Record<string, string> = {};
    const place: Record<string, string> = {};
    for (const [field, value] of Object.entries(info)) {
        (ADDRESS.includes(field) ? place : contact)[field] = value ?? '';
    }
    return { contact, address: { ...place, country: place.country || address.country || '' } };
}

/** Create page. */
export default function OrderCreatePage({ statuses, currencies, stores, storeId, token, form, address: block }: Props) {
    const t = useT();
    const errors = (usePage().props.errors ?? {}) as FieldErrors;
    const base = window.location.pathname.replace(/\/create\/?$/, '');
    const first = currencies.find((c) => c.base) ?? currencies[0];
    const [status, setStatus] = useState(String(statuses[0]?.[0] ?? 1));
    const [currency, setCurrency] = useState(first?.code ?? '');
    const [rate, setRate] = useState(first?.rate ?? '1');
    const [customer, setCustomer] = useState<{ id: string; name: string } | null>(null);
    const [contact, setContact] = useState<Record<string, string>>({});
    const [address, setAddress] = useState(block.values);
    const [money, setMoney] = useState({ shipping: '0', discount: '0', received: '0' });
    const [method, setMethod] = useState({ payment: '', shipping: '' });
    const [comment, setComment] = useState('');
    const [lines, setLines] = useState<DraftLine[]>([EMPTY_LINE]);
    const [once] = useState(token);
    const { busy, post } = usePost();
    const blocked = lines.some((line) => overStock(line.qty, line.product));
    const searchUrl = `${base}/product_search?store_id=${encodeURIComponent(storeId)}`;
    // WHY a new visit: the fields, methods, customers and products of the form are those of the store.
    const changeStore = (store: string) => router.get(`${base}/create`, { store_id: store });
    const submit = () =>
        post(`${base}/create`, {
            token: once,
            store_id: storeId,
            customer_id: customer?.id ?? null,
            status: Number(status),
            currency,
            exchange_rate: rate,
            contact: { ...contact, ...address },
            comment,
            payment_method: method.payment,
            shipping_method: method.shipping,
            ...money,
            lines: lines
                .filter((line) => line.productId)
                .map((line) => ({
                    product_id: line.productId,
                    qty: line.qty,
                    price: line.price,
                    tax: line.tax,
                    name: line.name,
                    options: line.options,
                })),
        });
    const field = (name: string, value: string, onChange: (v: string) => void, required = false) => (
        <FormField
            key={name}
            id={`order-${name}`}
            label={`${t(fieldLabel(name))}${required ? ' *' : ''}`}
            error={errors[name]}
            testId={`${TEST}-${name}`}
        >
            <Input
                id={`order-${name}`}
                value={value}
                invalid={!!errors[name]}
                onChange={onChange}
                testId={`${TEST}-${name}-input`}
            />
        </FormField>
    );
    return (
        <AdminLayout titleKey="admin.order.add_new_title">
            <div className="space-y-4" data-testid="admin-order-form-new">
                <Card testId={`${TEST}-head`}>
                    <div className="grid gap-3 md:grid-cols-4">
                        {stores ? (
                            <FormField
                                id="order-store"
                                label={t('admin.order.store')}
                                error={errors.store_id}
                                testId={`${TEST}-store`}
                            >
                                <Select
                                    id="order-store"
                                    value={storeId}
                                    options={stores}
                                    onChange={changeStore}
                                    testId="order-create-store-select"
                                />
                            </FormField>
                        ) : null}
                        <FormField
                            id="order-status"
                            label={t('admin.order.status')}
                            error={errors.status}
                            testId={`${TEST}-status`}
                        >
                            <Select
                                id="order-status"
                                value={status}
                                options={statuses.map(([id, name]) => ({ value: String(id), label: name }))}
                                onChange={setStatus}
                                testId={`${TEST}-status`}
                            />
                        </FormField>
                        <FormField
                            id="order-currency"
                            label={t('order.currency')}
                            error={errors.currency}
                            testId={`${TEST}-currency`}
                        >
                            <Select
                                id="order-currency"
                                value={currency}
                                options={currencies.map((c) => ({ value: c.code, label: c.code }))}
                                onChange={(code) => {
                                    setCurrency(code);
                                    setRate(currencies.find((c) => c.code === code)?.rate ?? '1');
                                }}
                                testId={`${TEST}-currency`}
                            />
                        </FormField>
                        <FormField
                            id="order-rate"
                            label={t('order.exchange_rate')}
                            error={errors.exchange_rate}
                            testId={`${TEST}-rate`}
                        >
                            <Input
                                id="order-rate"
                                value={rate}
                                onChange={setRate}
                                disabled={currencies.find((c) => c.code === currency)?.base}
                                testId={`${TEST}-rate`}
                            />
                        </FormField>
                    </div>
                </Card>
                <Card title={t('order.customer')} testId={`${TEST}-customer`}>
                    <CustomerPicker
                        base={base}
                        store={storeId}
                        chosen={customer}
                        onPick={(picked, info) => {
                            const filled = fromCustomer(info, address);
                            setCustomer(picked);
                            if (picked) {
                                setContact(filled.contact);
                                setAddress(filled.address);
                            }
                        }}
                        testId={`${TEST}-customer-picker`}
                    />
                    {errors.customer_id ? (
                        <p className="text-sm text-red-600 dark:text-red-400">{errors.customer_id}</p>
                    ) : null}
                    <div className="mt-3 grid gap-3 md:grid-cols-3">
                        {form.contact.map(({ name, required }) =>
                            field(
                                name,
                                contact[name] ?? '',
                                (value) => setContact({ ...contact, [name]: value }),
                                required,
                            ),
                        )}
                        {field('comment', comment, setComment)}
                        <MethodField
                            name="payment_method"
                            methods={form.paymentMethods}
                            stored=""
                            value={method.payment}
                            required={form.paymentRequired}
                            error={errors.payment_method}
                            onChange={(payment) => setMethod({ ...method, payment })}
                            testId={`${TEST}-payment-method`}
                        />
                        <MethodField
                            name="shipping_method"
                            methods={form.shippingMethods}
                            stored=""
                            value={method.shipping}
                            required={form.shippingRequired}
                            error={errors.shipping_method}
                            onChange={(shipping) => setMethod({ ...method, shipping })}
                            testId={`${TEST}-shipping-method`}
                        />
                    </div>
                    <div className="mt-3">
                        <OrderAddress
                            block={block}
                            values={address}
                            onChange={setAddress}
                            errors={errors}
                            testArea={TEST}
                        />
                    </div>
                </Card>
                <Card title={t('order.product')} testId={`${TEST}-lines`}>
                    <div className="space-y-3">
                        {lines.map((line, index) => (
                            <div key={index}>
                                <LineEditor
                                    line={line}
                                    index={index}
                                    searchUrl={searchUrl}
                                    taxLabel={t('admin.order.tax_rate')}
                                    onChange={(next) => setLines(lines.map((l, i) => (i === index ? next : l)))}
                                    onRemove={() => setLines(lines.filter((_, i) => i !== index))}
                                    testId={`${TEST}-line`}
                                />
                                {Object.entries(errors)
                                    .filter(([key]) => key.startsWith(`lines.${postedIndex(lines, index)}.`))
                                    .map(([key, message]) => (
                                        <p
                                            key={key}
                                            className="text-sm text-red-600 dark:text-red-400"
                                            role="alert"
                                            data-testid={`${TEST}-line-${index}-error`}
                                        >
                                            {message}
                                        </p>
                                    ))}
                            </div>
                        ))}
                        {errors.lines ? <p className="text-sm text-red-600 dark:text-red-400">{errors.lines}</p> : null}
                        <Button
                            variant="secondary"
                            onClick={() => setLines([...lines, EMPTY_LINE])}
                            testId={`${TEST}-add-line`}
                        >
                            {t('admin.order.add_product')}
                        </Button>
                    </div>
                </Card>
                <Card title={t('order.total')} testId={`${TEST}-money`}>
                    <div className="grid gap-3 md:grid-cols-3">
                        {(['shipping', 'discount', 'received'] as const).map((name) =>
                            field(name, money[name], (value) => setMoney({ ...money, [name]: value })),
                        )}
                    </div>
                </Card>
                <Button onClick={submit} disabled={blocked || busy} testId={`${TEST}-submit`}>
                    {t('action.save')}
                </Button>
            </div>
        </AdminLayout>
    );
}
