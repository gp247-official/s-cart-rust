/**
 * One tab per active language around the translated fields of a form (product, category, page…): the tab of a
 * language with a refused field is marked, so an error is never hidden behind another tab.
 *
 * AI-DLC: unit admin-shell · story US-AUI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-004
 * @aidlc-story US-UI-003
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { useState, type ReactNode } from 'react';

/** A language of the tabs. */
export type TabLanguage = { code: string; name: string };

type LanguageTabsProps = {
    languages: TabLanguage[];
    /** Whether the fields of `code` hold a refused value. */
    hasError?: (code: string) => boolean;
    /** Fields of one language. */
    children: (code: string) => ReactNode;
    testId: string;
};

/** Whether any field error key belongs to language `code` under `prefix` (`descriptions.vi.name`…). */
export function languageHasError(errors: Partial<Record<string, string>>, prefix: string, code: string): boolean {
    const start = `${prefix}.${code}.`;
    return Object.keys(errors).some((key) => key.startsWith(start) && Boolean(errors[key]));
}

/** Language tabs; the first language with an error opens first. */
export function LanguageTabs({ languages, hasError = () => false, children, testId }: LanguageTabsProps) {
    const firstError = languages.find((language) => hasError(language.code))?.code;
    const [chosen, setChosen] = useState<string | null>(null);
    const active = chosen ?? firstError ?? languages[0]?.code ?? '';
    return (
        <div data-testid={testId}>
            <div role="tablist" className="flex flex-wrap gap-1 border-b border-gray-200 dark:border-gray-700">
                {languages.map((language) => {
                    const selected = language.code === active;
                    const invalid = hasError(language.code);
                    return (
                        <button
                            key={language.code}
                            type="button"
                            role="tab"
                            id={`${testId}-tab-${language.code}`}
                            aria-selected={selected}
                            aria-controls={`${testId}-panel-${language.code}`}
                            onClick={() => setChosen(language.code)}
                            data-testid={`${testId}-tab-${language.code}`}
                            className={`-mb-px border-b-2 px-3 py-2 text-sm ${
                                selected
                                    ? 'border-brand-600 font-semibold text-brand-700 dark:text-brand-300'
                                    : 'border-transparent text-gray-600 hover:text-gray-900 dark:text-gray-300'
                            }`}
                        >
                            {language.name}
                            {invalid ? (
                                <span aria-hidden="true" className="ml-1 text-red-600 dark:text-red-400">
                                    •
                                </span>
                            ) : null}
                        </button>
                    );
                })}
            </div>
            {languages.map((language) => (
                <div
                    key={language.code}
                    role="tabpanel"
                    id={`${testId}-panel-${language.code}`}
                    aria-labelledby={`${testId}-tab-${language.code}`}
                    hidden={language.code !== active}
                    className="space-y-4 pt-4"
                >
                    {children(language.code)}
                </div>
            ))}
        </div>
    );
}
