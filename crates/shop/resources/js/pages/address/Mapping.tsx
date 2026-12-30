/**
 * Address lists (`shop::address/Mapping`, S-Cart PHP `AddressMappingForm`): for each country with an address
 * plugin, which shop field each list of the plugin fills, what happens to an address that is not in the list,
 * what customers will see, and what is still missing — for all stores or one store.
 *
 * AI-DLC: unit shop-address · story US-shop-address-field-mapping
 * @aidlc-unit shop-address
 * @aidlc-story US-shop-address-field-mapping
 * @aidlc-story US-shop-address-readiness-check
 * @aidlc-story US-shop-address-bundled-vn-provider
 * @aidlc-adr ADR-shop-address-form-block-react-jinja
 */

import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { FormField, Select, Toggle } from '@gp247-core/components/fields';
import { ReadinessList } from '@gp247-core/components/ReadinessList';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import { AddressFields, type BlockTexts } from '../../address/AddressFields';
import type { AddressSchema, AddressValues } from '../../address/types';

type Kind = 'list' | 'lookup' | 'derived';

type MappingProps = {
    countries: { code: string; name: string }[];
    country: string | null;
    target: string;
    stores: { value: string; label: string }[] | null;
    provider: { id: string; dataVersion: string } | null;
    components: { key: string; label: string; kind: Kind; parent: string | null; parent_label: string | null }[];
    fields: { name: string; label: string; shown: boolean }[];
    mapping: {
        strict: boolean;
        stored: boolean;
        targets: Record<string, string>;
        editable: Record<string, boolean>;
    } | null;
    preview: AddressSchema | null;
    readiness: {
        key: string;
        state: 'ok' | 'warning' | 'error';
        message: string;
        fix: string | null;
        fix_url: string | null;
    }[];
    urls: { screen: string; save: string; reset: string; endpoint: string; locale: string };
    blockTexts: BlockTexts;
    shopCountries: { code: string; name: string }[];
};

const TEST = 'shop-address-mapping';

/** Address lists page. */
export default function MappingPage(props: MappingProps) {
    const t = useT();
    const { countries, country, target, stores, provider, urls } = props;
    const visit = (nextCountry: string | null, nextTarget: string) =>
        router.visit(
            `${urls.screen}?country=${encodeURIComponent(nextCountry ?? '')}&target=${encodeURIComponent(nextTarget)}`,
        );
    return (
        <AdminLayout titleKey="admin.address_mapping.title">
            <div className="space-y-6" data-testid={TEST}>
                <Card title={t('admin.address_mapping.heading')} hint={t('admin.address_mapping.lead')}>
                    <div className="flex flex-wrap items-end gap-4">
                        {stores ? (
                            <div className="w-64">
                                <FormField id="address-target" label={t('admin.store')} testId={`${TEST}-target`}>
                                    <Select
                                        id="address-target"
                                        value={target}
                                        options={[
                                            { value: 'global', label: t('admin.address_mapping.scope_global') },
                                            ...stores,
                                        ]}
                                        testId={`${TEST}-target`}
                                        onChange={(value) => visit(country, value)}
                                    />
                                </FormField>
                            </div>
                        ) : null}
                        <div className="flex flex-wrap gap-2" role="tablist">
                            {countries.map((choice) => (
                                <Button
                                    key={choice.code}
                                    variant={choice.code === country ? 'primary' : 'secondary'}
                                    aria-pressed={choice.code === country}
                                    onClick={() => visit(choice.code, target)}
                                    testId={`${TEST}-country-${choice.code}`}
                                >
                                    {choice.name}
                                </Button>
                            ))}
                        </div>
                    </div>
                    {provider ? (
                        <p className="mt-3 text-sm text-gray-600 dark:text-gray-300" data-testid={`${TEST}-provider`}>
                            {t('admin.address_mapping.provider', { provider: provider.id })} ·{' '}
                            {t('admin.address_mapping.data_version', { version: provider.dataVersion })}
                        </p>
                    ) : null}
                </Card>
                {countries.length === 0 || !provider || !props.mapping ? (
                    <Card>
                        <EmptyState
                            message={
                                countries.length === 0
                                    ? t('admin.address_mapping.no_plugin')
                                    : t('admin.address_mapping.no_provider', { country: country ?? '' })
                            }
                            testId={`${TEST}-empty`}
                        />
                    </Card>
                ) : (
                    <MappingForm key={`${country}-${target}`} {...props} mapping={props.mapping} />
                )}
            </div>
        </AdminLayout>
    );
}

type FormData = {
    country: string;
    target: string;
    strict: boolean;
    targets: Record<string, string>;
    editable: Record<string, boolean>;
};

/** The mapping form, the preview and the readiness list of one country. */
function MappingForm(props: MappingProps & { mapping: NonNullable<MappingProps['mapping']> }) {
    const t = useT();
    const { components, fields, mapping, preview, readiness, urls, country, target } = props;
    const form = useForm<FormData>({
        country: country ?? '',
        target,
        strict: mapping.strict,
        targets: { ...mapping.targets },
        editable: { ...mapping.editable },
    });
    const [previewValues, setPreviewValues] = useState<AddressValues>({ country: country ?? '' });
    const kindLabel = (component: MappingProps['components'][number]) => {
        if (component.kind === 'lookup') {
            return t('admin.address_mapping.kind_lookup');
        }
        if (component.kind === 'derived') {
            return t('admin.address_mapping.kind_derived');
        }
        return component.parent_label
            ? t('admin.address_mapping.kind_child', { parent: component.parent_label })
            : t('admin.address_mapping.kind_list');
    };
    const fieldOptions = [
        { value: '', label: t('admin.address_mapping.not_used') },
        ...fields.map((f) => ({
            value: f.name,
            label: f.shown ? f.label : `${f.label} (${t('admin.address_mapping.field_off')})`,
        })),
    ];
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(urls.save, { preserveScroll: true });
    };
    const reset = () => router.post(urls.reset, { country: country ?? '', target }, { preserveScroll: true });
    const errors = form.errors as Record<string, string | undefined>;
    return (
        <>
            <form onSubmit={submit} className="space-y-6" data-testid={`${TEST}-form`}>
                <Card
                    title={t('admin.address_mapping.step_targets')}
                    hint={t('admin.address_mapping.step_targets_help')}
                >
                    <div className="-mx-4 overflow-x-auto">
                        <table className="stack-table">
                            <thead>
                                <tr>
                                    <th>{t('admin.address_mapping.col_plugin_list')}</th>
                                    <th>{t('admin.address_mapping.col_shop_field')}</th>
                                    <th>{t('admin.address_mapping.col_editable')}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {components.map((component) => (
                                    <tr key={component.key}>
                                        <td>
                                            <div className="font-medium text-gray-900 dark:text-gray-100">
                                                {component.label}
                                            </div>
                                            <div className="text-xs text-gray-500 dark:text-gray-400">
                                                {kindLabel(component)}
                                            </div>
                                        </td>
                                        <td data-label={t('admin.address_mapping.col_shop_field')}>
                                            <Select
                                                id={`target-${component.key}`}
                                                value={form.data.targets[component.key] ?? ''}
                                                options={fieldOptions}
                                                invalid={Boolean(errors[`targets.${component.key}`])}
                                                testId={`${TEST}-target-${component.key}`}
                                                onChange={(value) =>
                                                    form.setData('targets', {
                                                        ...form.data.targets,
                                                        [component.key]: value,
                                                    })
                                                }
                                            />
                                            {errors[`targets.${component.key}`] ? (
                                                <p
                                                    className="mt-1 text-sm text-red-600 dark:text-red-400"
                                                    data-testid={`${TEST}-target-${component.key}-error`}
                                                >
                                                    {errors[`targets.${component.key}`]}
                                                </p>
                                            ) : null}
                                        </td>
                                        <td data-label={t('admin.address_mapping.col_editable')}>
                                            {component.kind === 'derived' ? (
                                                <Toggle
                                                    id={`editable-${component.key}`}
                                                    checked={form.data.editable[component.key] ?? false}
                                                    label={t('admin.address_mapping.editable_hint')}
                                                    testId={`${TEST}-editable-${component.key}`}
                                                    onChange={(checked) =>
                                                        form.setData('editable', {
                                                            ...form.data.editable,
                                                            [component.key]: checked,
                                                        })
                                                    }
                                                />
                                            ) : null}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </Card>
                <Card title={t('admin.address_mapping.step_strict')}>
                    <fieldset className="space-y-2">
                        {[true, false].map((strict) => (
                            <label key={String(strict)} className="flex items-start gap-2 text-sm">
                                <input
                                    type="radio"
                                    name="strict"
                                    checked={form.data.strict === strict}
                                    onChange={() => form.setData('strict', strict)}
                                    data-testid={`${TEST}-strict-${strict ? 'refuse' : 'accept'}`}
                                />
                                <span>
                                    {t(
                                        strict
                                            ? 'admin.address_mapping.strict_refuse'
                                            : 'admin.address_mapping.strict_accept',
                                    )}
                                    <span className="block text-xs text-gray-500 dark:text-gray-400">
                                        {t(
                                            strict
                                                ? 'admin.address_mapping.strict_refuse_hint'
                                                : 'admin.address_mapping.strict_accept_hint',
                                        )}
                                    </span>
                                </span>
                            </label>
                        ))}
                    </fieldset>
                    {errors.mapping ? (
                        <p className="mt-4 text-sm text-red-600 dark:text-red-400" data-testid={`${TEST}-error`}>
                            {errors.mapping}
                        </p>
                    ) : null}
                    <div className="mt-6 flex gap-3">
                        <Button type="submit" busy={form.processing} testId={`${TEST}-save`}>
                            {t('action.save')}
                        </Button>
                        <Button variant="secondary" onClick={reset} testId={`${TEST}-reset`}>
                            {t('admin.address_mapping.reset')}
                        </Button>
                    </div>
                </Card>
            </form>
            <Card title={t('admin.address_mapping.step_preview')}>
                {preview ? (
                    <AddressFields
                        schema={preview}
                        endpoint={urls.endpoint}
                        locale={urls.locale}
                        countries={props.shopCountries}
                        values={previewValues}
                        onChange={setPreviewValues}
                        texts={props.blockTexts}
                        testArea={`${TEST}-preview`}
                    />
                ) : null}
            </Card>
            <Card title={t('admin.address_mapping.title')}>
                <ReadinessList
                    checks={readiness.map(({ fix, ...check }) => ({ ...check, fix_label: fix }))}
                    testId={`${TEST}-readiness`}
                    itemTestId={`${TEST}-check`}
                    fixTestId="shop-address-mapping-fix-link"
                />
            </Card>
        </>
    );
}
