/**
 * Change the signed-in administrator's password (`core::auth/ChangePassword`); also the forced step after a
 * `password_change_required` account signs in.
 *
 * AI-DLC: unit admin-shell · story US-AUI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-007
 * @aidlc-story US-admin-shell-password-as-typed
 */

import { Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { StatusMessage, SubmitButton, TextField } from '../../components/form';
import GuestLayout from '../../layouts/GuestLayout';
import { useT } from '../../lib/i18n';
import { adminUrl, statusMessage, type AdminSharedProps } from '../../lib/types';

type ChangePasswordProps = { required?: boolean };

/** Password change page. */
export default function ChangePassword({ required = false }: ChangePasswordProps) {
    return (
        <GuestLayout titleKey="admin.password_change">
            <ChangePasswordForm required={required} />
        </GuestLayout>
    );
}

function ChangePasswordForm({ required }: { required: boolean }) {
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const { app } = page.props;
    const form = useForm({ current_password: '', password: '', password_confirmation: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(adminUrl('/auth/change-password', app.adminPrefix), { onFinish: () => form.reset() });
    };
    return (
        <form onSubmit={submit} className="space-y-4" noValidate>
            <StatusMessage
                message={required ? t('admin.password_change_required') : undefined}
                testId="admin-shell-change-password-required"
            />
            <StatusMessage message={statusMessage(page)} testId="admin-shell-change-password-status" />
            <TextField
                label={t('admin.user.password_current')}
                name="current_password"
                type="password"
                value={form.data.current_password}
                error={form.errors.current_password}
                onChange={(value) => form.setData('current_password', value)}
                autoComplete="current-password"
                autoFocus
                testId="admin-shell-change-password-current"
            />
            <TextField
                label={t('admin.user.password')}
                name="password"
                type="password"
                value={form.data.password}
                error={form.errors.password}
                onChange={(value) => form.setData('password', value)}
                autoComplete="new-password"
                testId="admin-shell-change-password-new"
            />
            <TextField
                label={t('admin.user.password_confirmation')}
                name="password_confirmation"
                type="password"
                value={form.data.password_confirmation}
                error={form.errors.password_confirmation}
                onChange={(value) => form.setData('password_confirmation', value)}
                autoComplete="new-password"
                testId="admin-shell-change-password-confirmation"
            />
            <SubmitButton busy={form.processing} testId="admin-shell-change-password-submit">
                {t('action.save')}
            </SubmitButton>
            {required && (
                <Link
                    href={adminUrl('/auth/logout', app.adminPrefix)}
                    method="post"
                    as="button"
                    className="w-full text-center text-sm text-brand-600 hover:underline dark:text-brand-400"
                    data-testid="admin-shell-change-password-logout"
                >
                    {t('admin.logout')}
                </Link>
            )}
        </form>
    );
}
