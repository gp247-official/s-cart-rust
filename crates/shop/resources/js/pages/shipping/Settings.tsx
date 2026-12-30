/**
 * Shipping tab of the configuration hub (`shop::shipping/Settings`, S-Cart PHP `ShopConfigForm::shippingPanel`):
 * status with the carriers running for the store and what is still missing, the pick-up address (from the address
 * catalogue of its country when a provider serves it), the default parcel weight, tracking and COD settings.
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
 * @aidlc-unit shop-shipping
 * @aidlc-story US-shop-shipping-origin-config
 * @aidlc-story US-shop-shipping-readiness-check
 * @aidlc-story US-shop-shipping-address-codes
 * @aidlc-adr ADR-shop-shipping-settings-tab-and-origin
 */

import { useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, SwitchBadge } from '@gp247-core/components/Card';
import { Tabs, type TabLink } from '@gp247-core/components/Tabs';
import { ReadinessList } from '@gp247-core/components/ReadinessList';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import type { ReadinessItem } from '@gp247-core/lib/readiness';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { AddressFields, type BlockTexts } from '../../address/AddressFields';
import type { AddressSchema } from '../../address/types';
import { ConfigField, initialValues, type FormView } from '../../shipping/ConfigFields';
import { ORIGIN_FIELDS, blockToOrigin, capabilityKeys, originToBlock, type Capabilities } from '../../shipping/types';

type SettingsProps = {
    form: FormView;
    tabs: TabLink[];
    active: string;
    readiness: ReadinessItem[];
    carriers: { id: string; capabilities: Capabilities; settingsUrl: string | null }[];
    pluginsUrl: string;
    originBlock: {
        schema: AddressSchema;
        values: Record<string, string>;
        endpoint: string;
        locale: string;
        texts: BlockTexts;
    } | null;
    countries: { code: string; name: string }[];
};

const TEST = 'shop-shipping-settings';

/** Keys the address block edits instead of plain inputs. */
const BLOCK_KEYS = new Set([
    ...ORIGIN_FIELDS.map(([key]) => key).filter((key) => key !== 'shipping_origin_address'),
    'shipping_origin_meta',
]);

/** Shipping tab. */
export default function SettingsPage(props: SettingsProps) {
    const t = useT();
    const page = usePage<{ errors: FieldErrors }>();
    const errors = page.props.errors ?? {};
    const url = props.tabs.find((tab) => tab.key === props.active)?.url ?? window.location.pathname;
    const canWrite = useCan('POST', url);
    const data = useForm<{ values: Record<string, string> }>({ values: initialValues(props.form) });
    const [block, setBlock] = useState<Record<string, string>>(() =>
        props.originBlock ? originToBlock(data.data.values, props.originBlock.values) : {},
    );
    const setValue = (key: string, value: string) => data.setData('values', { ...data.data.values, [key]: value });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        data.transform((current) => ({
            values: props.originBlock ? blockToOrigin(current.values, block) : current.values,
        }));
        data.post(url, { preserveScroll: true });
    };
    const on = data.data.values.use_shipping === '1';

    return (
        <AdminLayout titleKey="admin.cfg_title">
            <Tabs tabs={props.tabs} active={props.active} testId="admin-shell-config-tab" />
            <form onSubmit={submit} noValidate className="space-y-6" data-testid={TEST}>
                {props.form.sections.map((section) => (
                    <Card
                        key={section.id}
                        title={section.title}
                        hint={section.hint}
                        testId={`${TEST}-section-${section.id}`}
                    >
                        {section.id === 'status' ? (
                            <div className="mb-4 space-y-3">
                                <p data-testid={`${TEST}-state`} data-on={on}>
                                    <SwitchBadge
                                        on={on}
                                        label={on ? t('admin.shipping.status_on') : t('admin.shipping.status_off')}
                                    />
                                </p>
                                {on ? null : (
                                    <p className="text-sm text-gray-600 dark:text-gray-300">
                                        {t('admin.shipping.status_off_note')}
                                    </p>
                                )}
                                <ReadinessList checks={props.readiness} testId={`${TEST}-readiness`} />
                                <div data-testid={`${TEST}-carriers`}>
                                    <p className="text-sm font-medium">{t('admin.shipping.providers')}</p>
                                    {props.carriers.length === 0 ? (
                                        <p className="text-sm text-gray-600 dark:text-gray-300">
                                            {t('admin.shipping.providers_none')}{' '}
                                            <a
                                                className="underline"
                                                href={props.pluginsUrl}
                                                data-testid={`${TEST}-open-plugins`}
                                            >
                                                {t('admin.shipping.open_plugins')}
                                            </a>
                                        </p>
                                    ) : (
                                        <ul className="text-sm">
                                            {props.carriers.map((carrier) => (
                                                <li key={carrier.id} data-testid={`${TEST}-carrier-${carrier.id}`}>
                                                    {carrier.settingsUrl ? (
                                                        <a
                                                            className="font-semibold underline"
                                                            href={carrier.settingsUrl}
                                                            data-testid={`${TEST}-carrier-${carrier.id}-settings`}
                                                        >
                                                            {carrier.id}
                                                        </a>
                                                    ) : (
                                                        <strong>{carrier.id}</strong>
                                                    )}
                                                    :{' '}
                                                    {capabilityKeys(carrier.capabilities)
                                                        .map((key) => t(key))
                                                        .join(', ')}
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </div>
                            </div>
                        ) : null}
                        <div className="grid gap-4 md:grid-cols-2">
                            {section.fields
                                .filter(
                                    (field) =>
                                        !(props.originBlock && BLOCK_KEYS.has(field.key)) &&
                                        field.key !== 'shipping_origin_meta',
                                )
                                .map((field) => (
                                    <ConfigField
                                        key={field.key}
                                        field={field}
                                        value={data.data.values[field.key] ?? ''}
                                        error={errors[`values.${field.key}`]}
                                        readOnly={!canWrite}
                                        testId={`${TEST}-${field.key}`}
                                        onChange={(value) => setValue(field.key, value)}
                                    />
                                ))}
                        </div>
                        {section.id === 'origin' && props.originBlock ? (
                            <div className="mt-4" data-testid={`${TEST}-origin-block`}>
                                <AddressFields
                                    schema={props.originBlock.schema}
                                    endpoint={props.originBlock.endpoint}
                                    locale={props.originBlock.locale}
                                    countries={props.countries}
                                    values={block}
                                    onChange={setBlock}
                                    texts={props.originBlock.texts}
                                    errors={{
                                        city: errors['values.shipping_origin_province'],
                                        ward: errors['values.shipping_origin_ward'],
                                        district: errors['values.shipping_origin_district'],
                                        address1: errors['values.shipping_origin_address'],
                                    }}
                                    testArea={`${TEST}-origin`}
                                />
                            </div>
                        ) : null}
                    </Card>
                ))}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={data.processing} testId={`${TEST}-submit`}>
                            {t('action.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </AdminLayout>
    );
}
