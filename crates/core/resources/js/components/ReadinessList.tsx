/**
 * Conditions a feature needs, each with a link to where it is fixed; and the card a configuration form shows them in,
 * where what is in place is folded away while something is missing.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-config-form-readiness
 * @aidlc-story US-shop-shipping-readiness-check
 * @aidlc-story US-shop-address-readiness-check
 */

import { useT } from '../lib/i18n';
import { overallState, parted, type ReadinessItem, type ReadinessState } from '../lib/readiness';

/** Colour of a condition. */
const TONE: Record<ReadinessState, string> = {
    ok: 'text-green-700 dark:text-green-400',
    warning: 'text-amber-700 dark:text-amber-400',
    error: 'text-red-700 dark:text-red-400',
};

/** Border of the card. */
const FRAME: Record<ReadinessState, string> = {
    ok: 'border-green-300 dark:border-green-800',
    warning: 'border-amber-300 dark:border-amber-700',
    error: 'border-red-300 dark:border-red-800',
};

type ReadinessListProps = { checks: ReadinessItem[]; testId: string; itemTestId?: string; fixTestId?: string };

/** The conditions as a list. */
export function ReadinessList({ checks, testId, itemTestId = testId, fixTestId }: ReadinessListProps) {
    return (
        <ul className="space-y-2 text-sm" data-testid={testId}>
            {checks.map((check) => (
                <li
                    key={check.key}
                    className={TONE[check.state]}
                    data-testid={`${itemTestId}-${check.key}`}
                    data-state={check.state}
                >
                    <span aria-hidden="true">{check.state === 'ok' ? '✓' : '!'}</span> {check.message}
                    {check.fix_label ? (
                        <>
                            {' '}
                            {check.fix_url ? (
                                <a
                                    href={check.fix_url}
                                    className="underline"
                                    data-testid={fixTestId ?? `${itemTestId}-${check.key}-fix`}
                                >
                                    {check.fix_label}
                                </a>
                            ) : (
                                <span className="text-xs text-gray-500 dark:text-gray-400">{check.fix_label}</span>
                            )}
                        </>
                    ) : null}
                </li>
            ))}
        </ul>
    );
}

/** The conditions of a configuration form; nothing for a form without any. */
export function ReadinessCard({ checks, testId }: { checks: ReadinessItem[]; testId: string }) {
    const t = useT();
    if (checks.length === 0) {
        return null;
    }
    const { missing, met } = parted(checks);
    const title = t(missing.length > 0 ? 'admin.config_form.readiness_title' : 'admin.config_form.readiness_complete');
    return (
        <section
            className={`rounded-lg border bg-white p-4 dark:bg-gray-800 ${FRAME[overallState(checks)]}`}
            data-testid={testId}
        >
            {missing.length > 0 ? (
                <>
                    <h2 className="mb-2 text-sm font-semibold">{title}</h2>
                    <ReadinessList checks={missing} testId={`${testId}-missing`} itemTestId={testId} />
                </>
            ) : null}
            {met.length > 0 ? (
                <details className={missing.length > 0 ? 'mt-3 text-sm' : 'text-sm'}>
                    <summary className="cursor-pointer" data-testid={`${testId}-met-toggle`}>
                        {missing.length > 0 ? `${t('admin.config_form.readiness_passed')} (${met.length})` : title}
                    </summary>
                    <div className="mt-2">
                        <ReadinessList checks={met} testId={`${testId}-met`} itemTestId={testId} />
                    </div>
                </details>
            ) : null}
        </section>
    );
}
