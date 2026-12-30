/**
 * Security headers screen (`core::security/SecurityHeaders`): one switch per header and the HSTS settings, saved at once.
 * Switching HSTS on or raising its period asks for confirmation; the server checks every rule again.
 *
 * AI-DLC: unit security-headers · story US-security-headers-settings
 * @aidlc-unit security-headers
 * @aidlc-story US-security-headers-settings
 * @aidlc-story US-security-headers-hsts-opt-in
 * @aidlc-story US-security-headers-emergency-off
 */

import { Button } from '../../components/Button';
import { useForm, usePage, type InertiaFormProps } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { Checkbox } from '../../components/form';
import { CONTROL } from '../../components/fields';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { preloadAllowed, raisesHsts, type HstsStep, type SecurityHeaderSettings } from '../../lib/securityHeaders';
import { adminUrl, type AdminSharedProps } from '../../lib/types';

type Grant = { feature: string; source: string };
type SecurityHeadersProps = {
    settings: SecurityHeaderSettings;
    steps: HstsStep[];
    granted: Grant[];
    site_is_https: boolean;
    emergency_off: boolean;
};
type Form = InertiaFormProps<SecurityHeaderSettings>;

const HEADERS = ['frame', 'nosniff', 'referrer', 'permissions'] as const;

/** `data-testid` of an element of the screen. */
const testId = (element: string) => `security-headers-settings-${element}`;

/** Security headers page. */
export default function SecurityHeaders({
    settings,
    steps,
    granted,
    site_is_https,
    emergency_off,
}: SecurityHeadersProps) {
    const t = useT();
    const { app } = usePage<AdminSharedProps>().props;
    const form = useForm<SecurityHeaderSettings>({ ...settings });
    const [confirming, setConfirming] = useState(false);
    const url = adminUrl('/security_headers', app.adminPrefix);
    const canWrite = useCan('POST', url);

    const send = () => {
        setConfirming(false);
        form.transform((data) => ({ ...data, hsts_preload: data.hsts_preload && preloadAllowed(data, steps) }));
        form.post(url, { preserveScroll: true });
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (raisesHsts(settings, form.data)) {
            setConfirming(true);
            return;
        }
        send();
    };

    return (
        <AdminLayout titleKey="admin.security_headers.title">
            <form onSubmit={submit} className="space-y-6" noValidate data-testid={testId('form')}>
                <p className="text-sm text-gray-600 dark:text-gray-300">{t('admin.security_headers.subtitle')}</p>
                {emergency_off ? (
                    <p
                        role="alert"
                        className="rounded border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
                        data-testid={testId('emergency-off')}
                    >
                        {t('admin.security_headers.emergency_off')}
                    </p>
                ) : null}
                <HeaderSwitches form={form} granted={granted} />
                <HstsSection form={form} steps={steps} siteIsHttps={site_is_https} />
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId('submit')}>
                            {t('admin.security_headers.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
            <ConfirmDialog
                open={confirming}
                message={t('admin.security_headers.hsts_confirm')}
                confirmLabel={t('action.confirm_yes')}
                cancelLabel={t('action.confirm_cancel')}
                busy={form.processing}
                testId={testId('hsts-confirm')}
                onConfirm={send}
                onCancel={() => setConfirming(false)}
            />
        </AdminLayout>
    );
}

/** The four header switches with their explanations, and the browser features extensions opened. */
function HeaderSwitches({ form, granted }: { form: Form; granted: Grant[] }) {
    const t = useT();
    return (
        <section className="space-y-4 rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800">
            {HEADERS.map((header) => (
                <div key={header} className="space-y-1">
                    <Checkbox
                        label={t(`admin.security_headers.${header}`)}
                        name={header}
                        checked={form.data[header]}
                        onChange={(checked) => form.setData(header, checked)}
                        testId={testId(header)}
                    />
                    <p className="pl-6 text-xs text-gray-500 dark:text-gray-400">
                        {t(`admin.security_headers.${header}_help`)}
                    </p>
                    <FieldError message={form.errors[header]} field={header} />
                </div>
            ))}
            {granted.length > 0 ? (
                <p className="pl-6 text-xs text-gray-600 dark:text-gray-300" data-testid={testId('granted')}>
                    {t('admin.security_headers.permissions_granted', {
                        features: granted.map((grant) => `${grant.feature} (${grant.source})`).join(', '),
                    })}
                </p>
            ) : null}
        </section>
    );
}

/** HSTS: the switch, the period, `includeSubDomains` and `preload`, locked while the site address is not HTTPS. */
function HstsSection({ form, steps, siteIsHttps }: { form: Form; steps: HstsStep[]; siteIsHttps: boolean }) {
    const t = useT();
    const canPreload = preloadAllowed(form.data, steps);
    return (
        <section className="space-y-4 rounded-lg border border-gray-200 bg-white p-6 dark:border-gray-700 dark:bg-gray-800">
            <h2 className="text-base font-semibold text-gray-900 dark:text-gray-100">
                {t('admin.security_headers.hsts')}
            </h2>
            <p className="text-xs text-gray-500 dark:text-gray-400">{t('admin.security_headers.hsts_help')}</p>
            {!siteIsHttps ? (
                <p className="text-sm text-red-700 dark:text-red-300" data-testid={testId('hsts-needs-https')}>
                    {t('admin.security_headers.error_hsts_needs_https')}
                </p>
            ) : null}
            <fieldset disabled={!siteIsHttps && !form.data.hsts_enabled} className="space-y-3">
                <Checkbox
                    label={t('admin.security_headers.hsts_enabled')}
                    name="hsts_enabled"
                    checked={form.data.hsts_enabled}
                    onChange={(checked) => form.setData('hsts_enabled', checked)}
                    testId={testId('hsts-enabled')}
                />
                <FieldError message={form.errors.hsts_enabled} field="hsts-enabled" />
                <label htmlFor="hsts_max_age" className="block text-sm text-gray-700 dark:text-gray-200">
                    {t('admin.security_headers.hsts_max_age')}
                    <select
                        id="hsts_max_age"
                        name="hsts_max_age"
                        value={form.data.hsts_max_age}
                        onChange={(event) => form.setData('hsts_max_age', Number(event.target.value))}
                        className={`${CONTROL} mt-1 max-w-48`}
                        data-testid={testId('hsts-max-age')}
                    >
                        {steps.map((step) => (
                            <option key={step.seconds} value={step.seconds}>
                                {t(step.label)}
                            </option>
                        ))}
                    </select>
                </label>
                <FieldError message={form.errors.hsts_max_age} field="hsts-max-age" />
                <Checkbox
                    label={t('admin.security_headers.hsts_subdomains')}
                    name="hsts_subdomains"
                    checked={form.data.hsts_subdomains}
                    onChange={(checked) => form.setData('hsts_subdomains', checked)}
                    testId={testId('hsts-subdomains')}
                />
                <fieldset disabled={!canPreload}>
                    <Checkbox
                        label={t('admin.security_headers.hsts_preload')}
                        name="hsts_preload"
                        checked={form.data.hsts_preload && canPreload}
                        onChange={(checked) => form.setData('hsts_preload', checked)}
                        testId={testId('hsts-preload')}
                    />
                </fieldset>
                <FieldError message={form.errors.hsts_preload} field="hsts-preload" />
                <p className="text-xs text-amber-700 dark:text-amber-300">{t('admin.security_headers.hsts_warning')}</p>
            </fieldset>
        </section>
    );
}

/** The server's message for one field, if any. */
function FieldError({ message, field }: { message?: string; field: string }) {
    return message ? (
        <p className="text-sm text-red-600 dark:text-red-400" data-testid={testId(`${field}-error`)}>
            {message}
        </p>
    ) : null;
}
