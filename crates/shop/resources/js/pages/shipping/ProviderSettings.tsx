/**
 * Settings screen of a bundled carrier (`shop::shipping/ProviderSettings`): its own fields, and the shop's shipping
 * checks that keep it out of checkout (S-Cart PHP ShippingStandard "Before you start").
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-readiness-check
 * @aidlc-unit shop-shipping
 * @aidlc-story US-shop-shipping-readiness-check
 * @aidlc-story US-shop-shipping-provider-contract
 * @aidlc-adr ADR-shop-shipping-bundled-standard-provider
 */

import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { ReadinessList } from '@gp247-core/components/ReadinessList';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import type { ReadinessItem } from '@gp247-core/lib/readiness';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { ConfigField, initialValues, type FormView } from '../../shipping/ConfigFields';

type ProviderSettingsProps = { form: FormView; readiness: ReadinessItem[] };

const TEST = 'shop-shipping-provider-settings';

/** Carrier settings. */
export default function ProviderSettingsPage({ form, readiness }: ProviderSettingsProps) {
    const t = useT();
    const page = usePage<{ errors: FieldErrors }>();
    const errors = page.props.errors ?? {};
    const url = window.location.pathname;
    const canWrite = useCan('POST', url);
    const data = useForm<{ values: Record<string, string> }>({ values: initialValues(form) });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        data.post(url, { preserveScroll: true });
    };
    return (
        <AdminLayout titleKey={form.title}>
            <div className="space-y-6" data-testid={TEST}>
                <Card title={t('admin.shipping.readiness')} testId={`${TEST}-readiness-card`}>
                    <ReadinessList checks={readiness} testId={`${TEST}-readiness`} />
                </Card>
                <form onSubmit={submit} noValidate className="space-y-6">
                    {form.sections.map((section) => (
                        <Card
                            key={section.id}
                            title={section.title}
                            hint={section.hint}
                            testId={`${TEST}-section-${section.id}`}
                        >
                            <div className="grid gap-4 md:grid-cols-2">
                                {section.fields.map((field) => (
                                    <ConfigField
                                        key={field.key}
                                        field={field}
                                        value={data.data.values[field.key] ?? ''}
                                        error={errors[`values.${field.key}`]}
                                        readOnly={!canWrite}
                                        testId={`${TEST}-${field.key}`}
                                        onChange={(value) =>
                                            data.setData('values', { ...data.data.values, [field.key]: value })
                                        }
                                    />
                                ))}
                            </div>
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
            </div>
        </AdminLayout>
    );
}
