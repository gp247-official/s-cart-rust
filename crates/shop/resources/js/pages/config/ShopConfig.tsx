/**
 * Shop settings (`shop::config/ShopConfig`): the shop's tab of the configuration hub, with one sub-tab per group of
 * settings. Field groups (product fields, customer fields) are drawn as rows of an on / off switch beside a
 * "required" switch; settings a store inherits from the shared base say so.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-005
 * @aidlc-story US-SADM-shop-config-into-hub
 * @aidlc-story US-SADM-shop-config-scope-levels
 * @aidlc-adr ADR-shop-admin-shop-config-hub-tabs
 */

import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { Toggle } from '@gp247-core/components/fields';
import { Tabs, type TabLink } from '@gp247-core/components/Tabs';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import type { AdminSharedProps, FieldErrors } from '@gp247-core/lib/types';
import { ConfigInput, initialValues, type ConfigFieldView, type SectionView } from '@gp247-core/pages/config/Form';
import { fieldRows, isFieldTable } from '../../config/pairs';

type ShopConfigProps = {
    form: { key: string; title: string; sections: SectionView[] };
    tabs: TabLink[];
    active: string;
    subTabs: TabLink[];
    activeSub: string;
    saveUrl: string;
    rootStore: boolean;
    mailOn: boolean;
    addressMappingUrl: string;
};

const testId = (element: string) => `shop-admin-config-${element}`;
// WHY: shop settings hold no secret, but the shared input needs the labels of its secret branch.
const NO_SECRET = { saved: '', notSet: '', clear: '', clearConfirm: '', keep: '' };

/** Shop settings page. */
export default function ShopConfigPage(props: ShopConfigProps) {
    const { form, tabs, active, subTabs, activeSub, saveUrl, mailOn, addressMappingUrl } = props;
    const t = useT();
    const page = usePage<AdminSharedProps & { errors: FieldErrors }>();
    const errors = page.props.errors ?? {};
    const data = useForm<{ values: Record<string, string> }>({ values: initialValues(form.sections) });
    const canWrite = useCan('POST', saveUrl);
    const setValue = (key: string, value: string) => data.setData('values', { ...data.data.values, [key]: value });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        data.post(saveUrl, { preserveScroll: true });
    };
    const input = (field: ConfigFieldView) => (
        <ConfigInput
            key={field.key}
            field={canWrite ? field : { ...field, readOnly: true }}
            value={data.data.values[field.key] ?? ''}
            error={errors[`values.${field.key}`]}
            secretLabels={NO_SECRET}
            globalHint={t('admin.shop_config.global_hint')}
            inheritedHint={t('admin.shop_config.inherited_hint')}
            onChange={(value) => setValue(field.key, value)}
            onClear={() => undefined}
            testId={testId(field.key)}
        />
    );
    const switchOf = (field: ConfigFieldView) => (
        <Toggle
            id={`shop-config-${field.key}`}
            checked={(data.data.values[field.key] ?? '') === '1'}
            label={field.label}
            disabled={!canWrite || field.readOnly || field.locked !== null}
            onChange={(on) => setValue(field.key, on ? '1' : '0')}
            testId={testId(field.key)}
        />
    );

    return (
        <AdminLayout titleKey="admin.cfg_title">
            <Tabs tabs={tabs} active={active} testId="admin-shell-config-tab" />
            <Tabs tabs={subTabs} active={activeSub} testId={testId('tab')} />
            {activeSub === 'sendmail' ? (
                <p className="mb-4 text-sm" data-testid={testId('mail-state')}>
                    {t(mailOn ? 'admin.shop_config.mail_on' : 'admin.shop_config.mail_off')}
                </p>
            ) : null}
            {activeSub === 'customer' ? (
                <p className="mb-4 text-sm">
                    <a href={addressMappingUrl} className="underline" data-testid={testId('customer-address-link')}>
                        {t('admin.shop_config.address_mapping_link')}
                    </a>
                </p>
            ) : null}
            <form onSubmit={submit} noValidate className="space-y-6" data-testid={testId(`form-${form.key}`)}>
                {form.sections.map((section) => (
                    <Card
                        key={section.id}
                        title={section.title}
                        hint={section.hint}
                        testId={testId(`section-${section.id}`)}
                    >
                        {isFieldTable(section.id) ? (
                            <div className="-mx-4 overflow-x-auto">
                                <table className="stack-table">
                                    <thead>
                                        <tr>
                                            <th>{t('admin.shop_config.col_field')}</th>
                                            <th>{t('admin.shop_config.col_enabled')}</th>
                                            <th>{t('admin.shop_config.required')}</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {section.id === 'customer_fields' ? (
                                            <tr data-testid={testId('row-first_name')}>
                                                <td>{t('admin.shop_config.first_name')}</td>
                                                <td data-label={t('admin.shop_config.col_enabled')}>{t('admin.on')}</td>
                                                <td data-label={t('admin.shop_config.required')}>{t('admin.on')}</td>
                                            </tr>
                                        ) : null}
                                        {fieldRows(section.fields).map(({ field, required }) => (
                                            <tr
                                                key={field.key}

                                                data-testid={testId(`row-${field.key}`)}
                                            >
                                                <td>
                                                    {field.label}
                                                    {field.inherited ? (
                                                        <span
                                                            className="ml-2 text-xs text-gray-500 dark:text-gray-400"
                                                            data-testid={testId(`inherited-${field.key}`)}
                                                        >
                                                            {t('admin.shop_config.inherited_hint')}
                                                        </span>
                                                    ) : null}
                                                    {field.locked ? (
                                                        <span className="ml-2 text-xs text-amber-700 dark:text-amber-400">
                                                            🔒 {field.locked.reason}
                                                        </span>
                                                    ) : null}
                                                </td>
                                                <td data-label={t('admin.shop_config.col_enabled')}>
                                                    {switchOf(field)}
                                                </td>
                                                <td data-label={t('admin.shop_config.required')}>
                                                    {required ? switchOf(required) : null}
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        ) : (
                            <div className="grid gap-4 md:grid-cols-2">{section.fields.map(input)}</div>
                        )}
                    </Card>
                ))}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={data.processing} testId={testId('save')}>
                            {t('action.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </AdminLayout>
    );
}
