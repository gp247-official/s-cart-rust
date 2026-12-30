/**
 * Password policy screen (`core::security/PasswordPolicy`): one block per registered audience, each saved on its own.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-password-policy-audiences
 * @aidlc-story US-admin-shell-password-policy-single-source
 */

import { Button } from '../../components/Button';
import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Checkbox, TextField } from '../../components/form';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

type PolicyValues = { min: number; max: number; letter: boolean; mixedcase: boolean; number: boolean; symbol: boolean };
type Audience = { key: string; label: string; values: PolicyValues };
type Bounds = { lowest_min: number; highest_max: number };
type PasswordPolicyProps = { audiences: Audience[]; bounds: Bounds };

const RULES = [
    ['letter', 'admin.password_policy.letter'],
    ['mixedcase', 'admin.password_policy.mixed'],
    ['number', 'admin.password_policy.number'],
    ['symbol', 'admin.password_policy.symbol'],
] as const;

/** Password policy page. */
export default function PasswordPolicy({ audiences, bounds }: PasswordPolicyProps) {
    return (
        <AdminLayout titleKey="admin.menu_titles.password_policy">
            {audiences.map((audience) => (
                <AudienceForm key={audience.key} audience={audience} bounds={bounds} />
            ))}
        </AdminLayout>
    );
}

function AudienceForm({ audience, bounds }: { audience: Audience; bounds: Bounds }) {
    const t = useT();
    const { app } = usePage<AdminSharedProps>().props;
    const { values } = audience;
    // WHY: lengths travel as text so the server reports a typo instead of the browser dropping it.
    const form = useForm({ ...values, min: String(values.min), max: String(values.max) });
    const testId = (element: string) => `admin-shell-password-policy-${audience.key}-${element}`;
    const url = adminUrl(`/password_policy/${encodeURIComponent(audience.key)}`, app.adminPrefix);
    const canWrite = useCan('POST', url);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(url, {
            preserveScroll: true,
        });
    };
    return (
        <form
            onSubmit={submit}
            className="space-y-4 rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800"
            noValidate
        >
            <h2 className="text-base font-semibold text-gray-900 dark:text-gray-100">{audience.label}</h2>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField
                    label={t('admin.password_policy.min')}
                    name={`${audience.key}-min`}
                    type="number"
                    min={bounds.lowest_min}
                    max={bounds.highest_max}
                    value={form.data.min}
                    error={form.errors.min}
                    onChange={(value) => form.setData('min', value)}
                    testId={testId('min')}
                />
                <TextField
                    label={t('admin.password_policy.max')}
                    name={`${audience.key}-max`}
                    type="number"
                    min={bounds.lowest_min}
                    max={bounds.highest_max}
                    value={form.data.max}
                    error={form.errors.max}
                    onChange={(value) => form.setData('max', value)}
                    testId={testId('max')}
                />
            </div>
            <div className="space-y-2">
                {RULES.map(([field, label]) => (
                    <Checkbox
                        key={field}
                        label={t(label)}
                        name={`${audience.key}-${field}`}
                        checked={form.data[field]}
                        onChange={(checked) => form.setData(field, checked)}
                        testId={testId(field)}
                    />
                ))}
            </div>
            {canWrite ? (
                <div className="flex justify-end">
                    <Button type="submit" busy={form.processing} testId={testId('submit')}>
                        {t('action.save')}
                    </Button>
                </div>
            ) : null}
        </form>
    );
}
