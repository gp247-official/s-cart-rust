/**
 * Customer form (`shop::customer/CustomerForm`, US-SADM-004): the profile fields the store's settings show, the
 * address block, the custom fields and — once the customer exists — the address book and the deletion. A password is
 * typed, never shown: leaving it blank keeps the stored one.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-004
 * @aidlc-story US-SADM-address-city-district
 * @aidlc-adr ADR-shop-admin-customer-write-service
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { CustomFields, type CustomFieldView } from '@gp247-core/components/CustomFields';
import { FormField, Input, Select, Toggle, type SelectOption } from '@gp247-core/components/fields';
import { StorePicker } from '@gp247-core/components/StorePicker';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { initialCustomValues, splitCustomValues, type CustomFieldValue } from '@gp247-core/lib/customField';
import { useT } from '@gp247-core/lib/i18n';
import { AddressFields, type BlockTexts } from '../../address/AddressFields';
import type { AddressOption, AddressSchema, AddressValues } from '../../address/types';
import { addressErrors, addressLine, fullName } from '../../customer/form';

type FieldState = { show: boolean; required: boolean };
type FieldSet = Record<
    'email' | 'lastName' | 'phone' | 'company' | 'birthday' | 'sex' | 'group' | 'nameKana',
    FieldState
>;

/** A customer as the server sends it (never with a password). */
type CustomerRecord = {
    id: string;
    firstName: string;
    lastName: string | null;
    firstNameKana: string | null;
    lastNameKana: string | null;
    email: string | null;
    phone: string | null;
    company: string | null;
    birthday: string | null;
    sex: number | null;
    group: number;
    status: number;
    storeId: string;
    addressId: string;
};

type AddressBlock = {
    schema: AddressSchema;
    values: AddressValues;
    endpoint: string;
    locale: string;
    texts: BlockTexts;
    countries: AddressOption[];
};

/** An address of the book. */
type AddressRow = {
    id: string;
    firstName: string;
    lastName: string | null;
    phone: string | null;
    postcode: string | null;
    city: string | null;
    district: string | null;
    ward: string | null;
    address1: string | null;
    address2: string | null;
    address3: string | null;
    country: string | null;
};

type CustomerFormProps = {
    record: CustomerRecord | null;
    fieldSet: FieldSet;
    addressBlock: AddressBlock;
    customFields: CustomFieldView[];
    stores: SelectOption[] | null;
    addresses: AddressRow[];
    editingAddress: AddressRow | null;
    addressBookBlock: AddressBlock | null;
    deletion: { orders: number; addresses: number; subscriptions: number } | null;
    limits: { name: number; email: number };
};

type ProfileData = {
    first_name: string;
    last_name: string;
    first_name_kana: string;
    last_name_kana: string;
    email: string;
    phone: string;
    company: string;
    birthday: string;
    sex: string;
    group: string;
    status: string;
    password: string;
    password_confirmation: string;
    store_id: string;
    address: AddressValues;
    custom_fields: Record<string, CustomFieldValue>;
};

const testId = (element: string) => `shop-admin-customer-${element}`;
const LIST_URL = (path: string) => path.replace(/\/(create|edit\/[^/]+)$/, '');

/** Customer form page. */
export default function CustomerFormPage(props: CustomerFormProps) {
    const { record, fieldSet, addressBlock, customFields, stores, limits } = props;
    const t = useT();
    const path = window.location.pathname;
    const listUrl = LIST_URL(path);
    const canWrite = useCan('POST', record ? path : listUrl);
    const [tab, setTab] = useState<'profile' | 'addresses'>(props.editingAddress ? 'addresses' : 'profile');
    const form = useForm<ProfileData>({
        first_name: record?.firstName ?? '',
        last_name: record?.lastName ?? '',
        first_name_kana: record?.firstNameKana ?? '',
        last_name_kana: record?.lastNameKana ?? '',
        email: record?.email ?? '',
        phone: record?.phone ?? '',
        company: record?.company ?? '',
        birthday: record?.birthday ?? '',
        sex: record?.sex === null || record?.sex === undefined ? '' : String(record.sex),
        group: record ? String(record.group) : '',
        status: record ? (record.status === 1 ? '1' : '0') : '1',
        password: '',
        password_confirmation: '',
        store_id: '',
        address: addressBlock.values,
        custom_fields: initialCustomValues(customFields),
    });
    const errors = form.errors as Partial<Record<string, string>>;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, ...splitCustomValues(data.custom_fields) }));
        form.post(record ? path : listUrl, {
            preserveScroll: true,
            // WHY: a typed password must not stay in the page once the server has it.
            onSuccess: () => form.setData((data) => ({ ...data, password: '', password_confirmation: '' })),
        });
    };
    const text = (
        name:
            | 'first_name'
            | 'last_name'
            | 'first_name_kana'
            | 'last_name_kana'
            | 'email'
            | 'phone'
            | 'company'
            | 'birthday',
        label: string,
        state: FieldState,
        options: { type?: string; max?: number } = {},
    ) =>
        state.show ? (
            <FormField
                id={`customer-${name}`}
                label={state.required ? `${label} *` : label}
                error={errors[name]}
                testId={testId(name)}
            >
                <Input
                    id={`customer-${name}`}
                    type={options.type ?? 'text'}
                    value={form.data[name]}
                    maxLength={options.max}
                    disabled={!canWrite}
                    invalid={Boolean(errors[name])}
                    onChange={(value) => form.setData(name, value)}
                    testId={testId(name)}
                />
            </FormField>
        ) : null;
    const always: FieldState = { show: true, required: true };

    return (
        <AdminLayout
            titleKey="admin.menu_titles.customer"
            heading={
                <span data-testid={testId('heading')}>
                    {record ? fullName(record.firstName, record.lastName) : t('admin.customer.add_new')}
                </span>
            }
            back={{ href: listUrl, label: t('admin.menu_titles.customer'), testId: testId('back') }}
        >
            {record ? (
                <div className="flex gap-2 border-b border-gray-200 dark:border-gray-700" role="tablist">
                    {(['profile', 'addresses'] as const).map((key) => (
                        <button
                            key={key}
                            type="button"
                            role="tab"
                            aria-selected={tab === key}
                            onClick={() => setTab(key)}
                            data-testid={testId(`tab-${key}`)}
                            className={`min-h-11 border-b-2 px-4 py-2 text-sm font-medium ${
                                tab === key
                                    ? 'border-brand-600 text-brand-700 dark:border-brand-300 dark:text-brand-300'
                                    : 'border-transparent text-gray-600 hover:text-gray-900 dark:text-gray-300'
                            }`}
                        >
                            {t(key === 'profile' ? 'admin.customer.tab_profile' : 'customer.address_list')}
                        </button>
                    ))}
                </div>
            ) : null}
            {tab === 'profile' ? (
                <form onSubmit={submit} noValidate className="space-y-6" data-testid={testId('form')}>
                    <Card title={t('admin.customer.tab_profile')} testId={testId('profile')}>
                        <div className="grid gap-4 md:grid-cols-2">
                            {!record && stores ? (
                                <StorePicker
                                    label={t('admin.catalog.choose_store')}
                                    stores={stores}
                                    value={form.data.store_id}
                                    error={errors.store_id}
                                    onChange={(value) => {
                                        form.setData('store_id', value);
                                        // WHY: each store decides which fields a customer has; show the ones
                                        // the save will check for the store just picked.
                                        router.get(path, value === '' ? {} : { store: value }, {
                                            only: ['fieldSet', 'addressBlock'],
                                            preserveState: true,
                                            preserveScroll: true,
                                            replace: true,
                                        });
                                    }}
                                    testId="customer-store-select"
                                />
                            ) : null}
                            {text('first_name', t('customer.first_name'), always, { max: limits.name })}
                            {text('last_name', t('customer.last_name'), fieldSet.lastName, { max: limits.name })}
                            {text('first_name_kana', t('customer.first_name_kana'), fieldSet.nameKana, {
                                max: limits.name,
                            })}
                            {text('last_name_kana', t('customer.last_name_kana'), fieldSet.nameKana, {
                                max: limits.name,
                            })}
                            {text('email', t('customer.email'), fieldSet.email, { type: 'email', max: limits.email })}
                            {text('phone', t('customer.phone'), fieldSet.phone)}
                            {text('company', t('customer.company'), fieldSet.company, { max: limits.name })}
                            {text('birthday', t('customer.birthday'), fieldSet.birthday, { type: 'date' })}
                            {fieldSet.sex.show ? (
                                <FormField
                                    id="customer-sex"
                                    label={fieldSet.sex.required ? `${t('customer.sex')} *` : t('customer.sex')}
                                    error={errors.sex}
                                    testId={testId('sex')}
                                >
                                    <Select
                                        id="customer-sex"
                                        value={form.data.sex}
                                        options={[
                                            { value: '', label: '--' },
                                            { value: '0', label: t('customer.sex_women') },
                                            { value: '1', label: t('customer.sex_men') },
                                            { value: '2', label: t('customer.sex_other') },
                                        ]}
                                        disabled={!canWrite}
                                        invalid={Boolean(errors.sex)}
                                        onChange={(value) => form.setData('sex', value)}
                                        testId={testId('sex')}
                                    />
                                </FormField>
                            ) : null}
                            {fieldSet.group.show ? (
                                <FormField
                                    id="customer-group"
                                    label={fieldSet.group.required ? `${t('customer.group')} *` : t('customer.group')}
                                    error={errors.group}
                                    testId={testId('group')}
                                >
                                    <Input
                                        id="customer-group"
                                        inputMode="numeric"
                                        value={form.data.group}
                                        disabled={!canWrite}
                                        invalid={Boolean(errors.group)}
                                        onChange={(value) => form.setData('group', value)}
                                        testId={testId('group')}
                                    />
                                </FormField>
                            ) : null}
                        </div>
                        <div className="mt-4 flex items-center gap-3">
                            <Toggle
                                id="customer-status"
                                checked={form.data.status === '1'}
                                label={t('customer.status')}
                                disabled={!canWrite}
                                onChange={(on) => form.setData('status', on ? '1' : '0')}
                                testId={testId('status')}
                            />
                            <span className="text-sm">{t('customer.status')}</span>
                        </div>
                    </Card>
                    <Card
                        title={t('customer.password')}
                        hint={record ? t('admin.customer.password_keep') : t('admin.customer.password_optional')}
                        testId={testId('password-card')}
                    >
                        <div className="grid gap-4 md:grid-cols-2">
                            {(['password', 'password_confirmation'] as const).map((name) => (
                                <FormField
                                    key={name}
                                    id={`customer-${name}`}
                                    label={t(name === 'password' ? 'customer.password' : 'customer.password_confirm')}
                                    error={errors[name]}
                                    testId={testId(name)}
                                >
                                    <Input
                                        id={`customer-${name}`}
                                        type="password"
                                        autoComplete="new-password"
                                        value={form.data[name]}
                                        disabled={!canWrite}
                                        invalid={Boolean(errors[name])}
                                        onChange={(value) => form.setData(name, value)}
                                        testId={testId(name)}
                                    />
                                </FormField>
                            ))}
                        </div>
                    </Card>
                    <Card title={t('customer.address_detail')} testId={testId('address-card')}>
                        <AddressFields
                            schema={addressBlock.schema}
                            endpoint={addressBlock.endpoint}
                            locale={addressBlock.locale}
                            countries={addressBlock.countries}
                            values={form.data.address}
                            onChange={(values) => form.setData('address', values)}
                            texts={addressBlock.texts}
                            errors={addressErrors(errors)}
                            testArea="shop-admin-customer"
                        />
                    </Card>
                    {customFields.length > 0 ? (
                        <Card title={t('admin.custom_field.section')} testId={testId('custom-fields-card')}>
                            <CustomFields
                                fields={customFields}
                                values={form.data.custom_fields}
                                errors={errors}
                                disabled={!canWrite}
                                onChange={(code, value) =>
                                    form.setData('custom_fields', { ...form.data.custom_fields, [code]: value })
                                }
                                testId={testId('custom-fields')}
                            />
                        </Card>
                    ) : null}
                    {canWrite ? (
                        <div className="flex justify-end">
                            <Button type="submit" busy={form.processing} testId={testId('save')}>
                                {t('action.save')}
                            </Button>
                        </div>
                    ) : null}
                </form>
            ) : null}
            {record && tab === 'addresses' ? (
                // WHY: the page keeps its state across a save; keyed by the address being edited, the form starts
                // again when the edit closes instead of offering the saved address as a new one.
                <AddressBook key={props.editingAddress?.id ?? 'new'} {...props} record={record} canWrite={canWrite} />
            ) : null}
            {record && props.deletion ? (
                <DeleteCustomer record={record} deletion={props.deletion} listUrl={listUrl} canWrite={canWrite} />
            ) : null}
        </AdminLayout>
    );
}

type AddressBookProps = CustomerFormProps & { record: CustomerRecord; canWrite: boolean };

/** The address book: the customer's addresses, the default one flagged, and the form adding or editing one. */
function AddressBook({
    record,
    addresses,
    editingAddress,
    addressBookBlock,
    fieldSet,
    canWrite,
    limits,
}: AddressBookProps) {
    const t = useT();
    const path = window.location.pathname;
    const form = useForm<{ first_name: string; last_name: string; phone: string; address: AddressValues }>({
        first_name: editingAddress?.firstName ?? '',
        last_name: editingAddress?.lastName ?? '',
        phone: editingAddress?.phone ?? '',
        address: addressBookBlock?.values ?? {},
    });
    const errors = form.errors as Partial<Record<string, string>>;
    // WHY: deleting an address or making it the default is posted outside the form, so a refusal arrives with the
    // page, not in the form's own errors.
    const pageErrors = usePage().props.errors as Partial<Record<string, string>> | undefined;
    const refusal = pageErrors?.id ?? errors.id;
    const [removing, setRemoving] = useState<AddressRow | null>(null);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(editingAddress ? `${path}/address/${editingAddress.id}` : `${path}/address`, {
            preserveScroll: true,
            // WHY: an added address must not stay in the form, where a second click would add it again.
            onSuccess: () => (editingAddress ? undefined : form.reset()),
        });
    };
    return (
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
            <Card title={t('customer.address_list')} testId={testId('address-list')}>
                <ul className="divide-y divide-gray-100 dark:divide-gray-700">
                    {addresses.map((address) => (
                        <li key={address.id} className="py-3 text-sm" data-testid="shop-admin-customer-address-item">
                            <p className="font-medium">
                                {fullName(address.firstName, address.lastName)}
                                {address.id === record.addressId ? (
                                    <span
                                        className="ml-2 rounded bg-brand-100 px-2 py-0.5 text-xs text-brand-800 dark:bg-brand-900 dark:text-brand-100"
                                        data-testid={testId('address-default-badge')}
                                    >
                                        {t('customer.default')}
                                    </span>
                                ) : null}
                            </p>
                            <p>
                                {addressLine([
                                    address.address1,
                                    address.address2,
                                    address.address3,
                                    address.ward,
                                    address.district,
                                    address.city,
                                    address.postcode,
                                    address.country,
                                ])}
                            </p>
                            {address.phone ? <p>{address.phone}</p> : null}
                            {canWrite ? (
                                <div className="mt-2 flex flex-wrap gap-2">
                                    <Button
                                        variant="ghost"
                                        onClick={() =>
                                            router.get(path, { address: address.id }, { preserveScroll: true })
                                        }
                                        testId={testId('address-edit')}
                                    >
                                        {t('action.edit')}
                                    </Button>
                                    {address.id !== record.addressId ? (
                                        <Button
                                            variant="ghost"
                                            onClick={() =>
                                                router.post(
                                                    `${path}/address/${address.id}/default`,
                                                    {},
                                                    { preserveScroll: true },
                                                )
                                            }
                                            testId={testId('address-set-default')}
                                        >
                                            {t('customer.address_set_default')}
                                        </Button>
                                    ) : null}
                                    <Button
                                        variant="ghost"
                                        onClick={() => setRemoving(address)}
                                        testId={testId('address-delete')}
                                    >
                                        {t('action.delete')}
                                    </Button>
                                </div>
                            ) : null}
                        </li>
                    ))}
                </ul>
                {refusal ? (
                    <p
                        role="alert"
                        className="mt-2 text-sm text-red-600 dark:text-red-400"
                        data-testid={testId('address-error')}
                    >
                        {refusal}
                    </p>
                ) : null}
            </Card>
            {canWrite && addressBookBlock ? (
                <Card
                    title={editingAddress ? t('action.edit') : t('customer.address_add')}
                    testId={testId('address-form-card')}
                    actions={
                        editingAddress ? (
                            <Button
                                variant="ghost"
                                onClick={() => router.get(path, {}, { preserveScroll: true })}
                                testId={testId('address-edit-close')}
                            >
                                {t('action.confirm_cancel')}
                            </Button>
                        ) : null
                    }
                >
                    <form onSubmit={submit} noValidate className="space-y-4" data-testid={testId('address-form')}>
                        <div className="grid gap-4 md:grid-cols-2">
                            <FormField
                                id="address-first-name"
                                label={`${t('customer.first_name')} *`}
                                error={errors.first_name}
                                testId={testId('address-first-name')}
                            >
                                <Input
                                    id="address-first-name"
                                    value={form.data.first_name}
                                    maxLength={limits.name}
                                    invalid={Boolean(errors.first_name)}
                                    onChange={(value) => form.setData('first_name', value)}
                                    testId={testId('address-first-name')}
                                />
                            </FormField>
                            {fieldSet.lastName.show ? (
                                <FormField
                                    id="address-last-name"
                                    label={
                                        fieldSet.lastName.required
                                            ? `${t('customer.last_name')} *`
                                            : t('customer.last_name')
                                    }
                                    error={errors.last_name}
                                    testId={testId('address-last-name')}
                                >
                                    <Input
                                        id="address-last-name"
                                        value={form.data.last_name}
                                        maxLength={limits.name}
                                        invalid={Boolean(errors.last_name)}
                                        onChange={(value) => form.setData('last_name', value)}
                                        testId={testId('address-last-name')}
                                    />
                                </FormField>
                            ) : null}
                            {fieldSet.phone.show ? (
                                <FormField
                                    id="address-phone"
                                    label={fieldSet.phone.required ? `${t('customer.phone')} *` : t('customer.phone')}
                                    error={errors.phone}
                                    testId={testId('address-phone')}
                                >
                                    <Input
                                        id="address-phone"
                                        value={form.data.phone}
                                        invalid={Boolean(errors.phone)}
                                        onChange={(value) => form.setData('phone', value)}
                                        testId={testId('address-phone')}
                                    />
                                </FormField>
                            ) : null}
                        </div>
                        <AddressFields
                            schema={addressBookBlock.schema}
                            endpoint={addressBookBlock.endpoint}
                            locale={addressBookBlock.locale}
                            countries={addressBookBlock.countries}
                            values={form.data.address}
                            onChange={(values) => form.setData('address', values)}
                            texts={addressBookBlock.texts}
                            errors={addressErrors(errors)}
                            testArea="shop-admin-customer-book"
                        />
                        <div className="flex justify-end">
                            <Button type="submit" busy={form.processing} testId={testId('address-save')}>
                                {editingAddress ? t('action.save') : t('action.add')}
                            </Button>
                        </div>
                    </form>
                </Card>
            ) : null}
            <ConfirmDialog
                open={removing !== null}
                message={t('action.delete_confirm')}
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                onConfirm={() => {
                    if (removing) {
                        router.post(
                            `${path}/address/${removing.id}/delete`,
                            {},
                            { preserveScroll: true, onFinish: () => setRemoving(null) },
                        );
                    }
                }}
                onCancel={() => setRemoving(null)}
                testId={testId('address-delete-dialog')}
            />
        </div>
    );
}

type DeleteCustomerProps = {
    record: CustomerRecord;
    deletion: { orders: number; addresses: number; subscriptions: number };
    listUrl: string;
    canWrite: boolean;
};

/** The deletion of the customer: what goes with them, or why it is refused while orders hold their data. */
function DeleteCustomer({ record, deletion, listUrl, canWrite }: DeleteCustomerProps) {
    const t = useT();
    const [asking, setAsking] = useState(false);
    const [busy, setBusy] = useState(false);
    if (!canWrite) {
        return null;
    }
    const blocked = deletion.orders > 0;
    return (
        <div className="mt-8">
            <Card title={t('admin.customer.delete_title')} testId="customer-privacy-delete-card">
                <p className="text-sm" data-testid="customer-privacy-delete-summary">
                    {blocked
                        ? t('admin.customer.delete_blocked_orders', { count: String(deletion.orders) })
                        : t('admin.customer.delete_summary', {
                              addresses: String(deletion.addresses),
                              subscriptions: String(deletion.subscriptions),
                          })}
                </p>
                {blocked ? null : (
                    <div className="mt-3">
                        <Button variant="danger" onClick={() => setAsking(true)} testId="customer-privacy-list-delete">
                            {t('action.delete')}
                        </Button>
                    </div>
                )}
            </Card>
            <ConfirmDialog
                open={asking}
                message={t('admin.customer.delete_confirm')}
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() =>
                    router.post(
                        `${listUrl}/delete`,
                        { ids: [record.id] },
                        {
                            onStart: () => setBusy(true),
                            onFinish: () => {
                                setBusy(false);
                                setAsking(false);
                            },
                        },
                    )
                }
                onCancel={() => setAsking(false)}
                testId="customer-privacy-delete-dialog"
            />
        </div>
    );
}
