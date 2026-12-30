/**
 * Request a password reset link by e-mail (`core::auth/ForgotPassword`). The answer is the same whether or not
 * the address belongs to an administrator.
 *
 * AI-DLC: unit admin-shell · story US-AUI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-007
 */

import { Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { StatusMessage, SubmitButton, TextField } from '../../components/form';
import GuestLayout from '../../layouts/GuestLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, statusMessage, type AdminSharedProps } from '../../lib/types';

/** Forgotten password page. */
export default function ForgotPassword() {
    return (
        <GuestLayout titleKey="admin.password_forgot">
            <ForgotPasswordForm />
        </GuestLayout>
    );
}

function ForgotPasswordForm() {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const { app } = page.props;
    const form = useForm({ email: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(adminUrl('/auth/forgot', app.adminPrefix));
    };
    return (
        <form onSubmit={submit} className="space-y-4" noValidate>
            <StatusMessage message={statusMessage(page)} testId="admin-shell-forgot-status" />
            <TextField
                label={t('admin.user.email')}
                name="email"
                type="email"
                value={form.data.email}
                error={form.errors.email}
                onChange={(value) => form.setData('email', value)}
                autoComplete="email"
                autoFocus
                testId="admin-shell-forgot-email"
            />
            <SubmitButton busy={form.processing} testId="admin-shell-forgot-submit">
                {t('action.submit')}
            </SubmitButton>
            <Link
                href={adminUrl('/auth/login', app.adminPrefix)}
                className="block text-center text-sm text-brand-600 dark:text-brand-300 hover:underline"
                data-testid="admin-shell-forgot-back-link"
            >
                {t('admin.back')}
            </Link>
        </form>
    );
}
