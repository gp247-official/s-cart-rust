/**
 * Error page (`core::Error`): inside the admin frame for an administrator, so the menu still leads on; branded and
 * translated for a guest of the admin area; plain elsewhere (the application's `error_page`). Shared props may be missing on an error page, so every one is optional.
 *
 * AI-DLC: unit admin-shell · story US-AUI-006
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-006
 * @aidlc-story US-admin-shell-inertia-react-shell
 */

import { Head } from '@inertiajs/react';
import { ButtonLink } from '../components/Button';
import { SURFACE } from '../components/Card';
import AdminLayout from '../layouts/AdminLayout';
import { I18nProvider, useT } from '../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../lib/types';

type ErrorProps = Partial<AdminSharedProps> & { error: { status: number; message: string } };

/** Translation keys of the title and explanation for the statuses an administrator meets. */
const MESSAGES: Record<number, [string, string]> = {
    403: ['admin.deny', 'admin.deny_msg'],
    404: ['admin.error', 'admin.page_not_found'],
    500: ['admin.error', 'admin.server_error'],
};

/** Error page. */
export default function Error(props: ErrorProps) {
    const { error, app, i18n } = props;
    if (app === undefined || i18n === undefined) {
        return <PlainError status={error.status} message={error.message} />;
    }
    if (props.auth?.user && props.menu) {
        return (
            <AdminLayout titleKey={MESSAGES[error.status]?.[0] ?? 'admin.error'}>
                <div className={`${SURFACE} px-4 py-12`}>
                    <Explanation status={error.status} message={error.message} adminPrefix={app.adminPrefix} />
                </div>
            </AdminLayout>
        );
    }
    return (
        <I18nProvider url={i18n.url}>
            <GuestError
                status={error.status}
                message={error.message}
                siteName={app.name}
                adminPrefix={app.adminPrefix}
            />
        </I18nProvider>
    );
}

function PlainError({ status, message }: { status: number; message: string }) {
    return (
        <div className="flex min-h-screen items-center justify-center bg-white dark:bg-gray-800 px-6 text-gray-900 dark:text-gray-100">
            <Head title={`${status}`} />
            <main className="flex items-center gap-4 text-gray-500 dark:text-gray-400">
                <span className="border-r border-gray-200 dark:border-gray-700 pr-4 text-lg font-medium text-gray-900 dark:text-gray-100">
                    {status}
                </span>
                <p className="text-sm">{message}</p>
            </main>
        </div>
    );
}

type ExplanationProps = { status: number; message: string; adminPrefix: string };

/** What happened, and the way back to the start page. */
function Explanation({ status, message, adminPrefix }: ExplanationProps) {
    const t = useT();
    const keys = MESSAGES[status];
    return (
        <div className="space-y-4 text-center" data-testid="admin-shell-error-page">
            <p className="text-5xl font-bold text-brand-600 dark:text-brand-300" data-testid="admin-shell-error-status">
                {status}
            </p>
            <p className="text-gray-700 dark:text-gray-200">{keys ? t(keys[1]) : message}</p>
            <ButtonLink href={adminUrl('', adminPrefix) || '/'} testId="admin-shell-error-home-link">
                {t('admin.back_to_dashboard')}
            </ButtonLink>
        </div>
    );
}

/** The error for somebody who is not signed in: no menu, only the name of the site. */
function GuestError({ siteName, ...explanation }: ExplanationProps & { siteName: string }) {
    const t = useT();
    const keys = MESSAGES[explanation.status];
    const title = keys ? t(keys[0]) : explanation.message;
    return (
        <div className="flex min-h-screen items-center justify-center bg-gray-100 px-4 dark:bg-gray-950 dark:text-gray-100">
            <Head title={`${explanation.status} · ${title}`} />
            <main className={`w-full max-w-md space-y-4 p-8 text-center ${SURFACE}`}>
                <p className="text-sm font-semibold text-gray-500 dark:text-gray-400">{siteName}</p>
                <h1 className="text-lg font-semibold">{title}</h1>
                <Explanation {...explanation} />
            </main>
        </div>
    );
}
