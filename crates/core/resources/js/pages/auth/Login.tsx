/**
 * Admin sign-in screen (`core::auth/Login`).
 *
 * AI-DLC: unit admin-shell · story US-AUI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-007
 * @aidlc-story US-admin-shell-password-as-typed
 */

import { Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Checkbox, StatusMessage, SubmitButton, TextField } from '../../components/form';
import GuestLayout from '../../layouts/GuestLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, statusMessage, type AdminSharedProps } from '../../lib/types';

/** Sign-in page. */
export default function Login() {
    return (
        <GuestLayout titleKey="admin.login">
            <LoginForm />
        </GuestLayout>
    );
}

function LoginForm() {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const { app } = page.props;
    const form = useForm({ username: '', password: '', remember: false });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(adminUrl('/auth/login', app.adminPrefix), { onFinish: () => form.reset('password') });
    };
    return (
        <form onSubmit={submit} className="space-y-4" noValidate>
            <StatusMessage message={statusMessage(page)} testId="admin-shell-login-status" />
            <TextField
                label={t('admin.user.username')}
                name="username"
                value={form.data.username}
                error={form.errors.username}
                onChange={(value) => form.setData('username', value)}
                autoComplete="username"
                autoFocus
                testId="admin-shell-login-username"
            />
            {/* WHY: the password is sent exactly as typed (US-admin-shell-password-as-typed): no trimming here. */}
            <TextField
                label={t('admin.user.password')}
                name="password"
                type="password"
                value={form.data.password}
                error={form.errors.password}
                onChange={(value) => form.setData('password', value)}
                autoComplete="current-password"
                testId="admin-shell-login-password"
            />
            <div className="flex items-center justify-between">
                <Checkbox
                    label={t('admin.user.remember_me')}
                    name="remember"
                    checked={form.data.remember}
                    onChange={(checked) => form.setData('remember', checked)}
                    testId="admin-shell-login-remember"
                />
                <Link
                    href={adminUrl('/auth/forgot', app.adminPrefix)}
                    className="inline-flex min-h-6 items-center text-sm text-brand-600 dark:text-brand-300 hover:underline"
                    data-testid="admin-shell-login-forgot-link"
                >
                    {t('admin.password_forgot')}
                </Link>
            </div>
            <SubmitButton busy={form.processing} testId="admin-shell-login-submit">
                {t('action.login')}
            </SubmitButton>
        </form>
    );
}
