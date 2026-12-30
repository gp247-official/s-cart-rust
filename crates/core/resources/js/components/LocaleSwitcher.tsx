/**
 * Admin language switcher (ADR-admin-shell-admin-client-i18n decision 5): posts the chosen language, the server keeps
 * it in the session and Inertia reloads the page with the new dictionary. Hidden when one language is offered.
 * Also sets the document language and direction.
 *
 * AI-DLC: unit admin-shell · story US-UI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-007
 * @aidlc-adr ADR-admin-shell-admin-client-i18n
 */

import { router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { useT } from '../lib/i18n';
import { adminUrl, type AdminSharedProps } from '../lib/types';

/** Select of the active admin languages; a refused language shows the server's message under it. */
export function LocaleSwitcher({ testId }: { testId: string }) {
    const t = useT();
    const { locale, locales, app } = usePage<AdminSharedProps>().props;
    const current = locales.find((language) => language.code === locale);
    const [error, setError] = useState<string | null>(null);
    useEffect(() => {
        document.documentElement.lang = locale;
        document.documentElement.dir = current?.rtl ? 'rtl' : 'ltr';
    }, [locale, current?.rtl]);
    if (locales.length < 2) {
        return null;
    }
    return (
        <span className="inline-flex flex-col items-end">
            <select
                value={locale}
                aria-label={t('admin.select_language')}
                aria-invalid={error ? true : undefined}
                onChange={(event) =>
                    router.post(
                        adminUrl('/locale', app.adminPrefix),
                        { code: event.target.value },
                        {
                            preserveScroll: true,
                            onSuccess: () => setError(null),
                            onError: (errors) => setError(errors.code ?? null),
                        },
                    )
                }
                data-testid={testId}
                className="min-h-11 max-w-28 rounded-md bg-transparent px-2 text-sm hover:bg-gray-100 dark:bg-gray-800 dark:hover:bg-gray-700"
            >
                {locales.map((language) => (
                    <option key={language.code} value={language.code}>
                        {language.name}
                    </option>
                ))}
            </select>
            {error ? (
                <span
                    role="alert"
                    className="mt-1 text-xs text-red-600 dark:text-red-400"
                    data-testid={`${testId}-error`}
                >
                    {error}
                </span>
            ) : null}
        </span>
    );
}
