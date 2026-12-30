/**
 * Choose a new password from a reset link (`core::auth/ResetPassword`).
 *
 * AI-DLC: unit admin-shell · story US-AUI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-007
 * @aidlc-story US-admin-shell-password-as-typed
 */

import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { StatusMessage, SubmitButton, TextField } from '../../components/form';
import GuestLayout from '../../layouts/GuestLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, statusMessage, type AdminSharedProps } from '../../lib/types';

type ResetPasswordProps = { token: string; username: string };

/** Password reset page. */
export default function ResetPassword({ token, username }: ResetPasswordProps) {
    return (
        <GuestLayout titleKey="admin.password_reset">
            <ResetPasswordForm token={token} username={username} />
        </GuestLayout>
    );
}

function ResetPasswordForm({ token, username }: ResetPasswordProps) {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const { app } = page.props;
    const form = useForm({ token, username, password: '', password_confirmation: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(adminUrl('/auth/reset', app.adminPrefix), {
            onFinish: () => form.reset('password', 'password_confirmation'),
        });
    };
    return (
        <form onSubmit={submit} className="space-y-4" noValidate>
            <StatusMessage message={statusMessage(page)} testId="admin-shell-reset-status" />
            <TextField
                label={t('admin.user.username')}
                name="username"
                value={form.data.username}
                error={form.errors.username}
                onChange={(value) => form.setData('username', value)}
                autoComplete="username"
                testId="admin-shell-reset-username"
            />
            <TextField
                label={t('admin.user.password')}
                name="password"
                type="password"
                value={form.data.password}
                error={form.errors.password}
                onChange={(value) => form.setData('password', value)}
                autoComplete="new-password"
                autoFocus
                testId="admin-shell-reset-password"
            />
            <TextField
                label={t('admin.user.password_confirmation')}
                name="password_confirmation"
                type="password"
                value={form.data.password_confirmation}
                error={form.errors.password_confirmation}
                onChange={(value) => form.setData('password_confirmation', value)}
                autoComplete="new-password"
                testId="admin-shell-reset-password-confirmation"
            />
            <SubmitButton busy={form.processing} testId="admin-shell-reset-submit">
                {t('admin.reset')}
            </SubmitButton>
        </form>
    );
}
