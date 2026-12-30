/**
 * Layout of the admin screens a guest sees (sign-in, forgotten password, reset) and of the forced password change.
 * Children render inside the dictionary provider, so they call `useT()` themselves.
 *
 * AI-DLC: unit admin-shell · story US-AUI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-007
 */

import { Head, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { LocaleSwitcher } from '../components/LocaleSwitcher';
import { I18nProvider, useT } from '../lib/i18n';
import type { AdminSharedProps } from '../lib/types';

type GuestLayoutProps = { titleKey: string; children: ReactNode };

/** Centred card with the site name, shown once the admin dictionary is loaded. */
export default function GuestLayout({ titleKey, children }: GuestLayoutProps) {
    const { i18n } = usePage<AdminSharedProps>().props;
    return (
        <I18nProvider url={i18n.url}>
            <GuestFrame titleKey={titleKey}>{children}</GuestFrame>
        </I18nProvider>
    );
}

function GuestFrame({ titleKey, children }: GuestLayoutProps) {
    const t = useT();
    const { app } = usePage<AdminSharedProps>().props;
    const title = t(titleKey);
    return (
        <>
            <Head title={title} />
            <div className="flex min-h-screen items-center justify-center bg-gray-100 dark:bg-gray-700 px-4">
                <main className="w-full max-w-sm space-y-6 rounded-lg border border-gray-200 bg-white p-8 dark:border-gray-700 dark:bg-gray-800">
                    <div className="space-y-1 text-center">
                        <p className="text-lg font-semibold text-gray-900 dark:text-gray-100">{app.name}</p>
                        <h1 className="text-sm text-gray-600 dark:text-gray-300">{title}</h1>
                    </div>
                    {children}
                    <div className="flex justify-center">
                        <LocaleSwitcher testId="admin-shell-guest-locale" />
                    </div>
                </main>
            </div>
        </>
    );
}
