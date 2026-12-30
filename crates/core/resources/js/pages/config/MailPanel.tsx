/**
 * Panel under the Email & SMTP form: warnings when the store's mail does not reach anybody, and a test mail sent with
 * the saved settings, the way real mail goes. Shows no SMTP setting of its own.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-mail-test-send
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-mail-test-send
 * @aidlc-story US-admin-shell-mail-delivery-warning
 * @aidlc-adr ADR-admin-shell-mail-test-and-warning
 */

import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import { describedBy, FormField, Input } from '../../components/fields';
import { useT } from '../../lib/i18n';
import type { FieldErrors } from '../../lib/types';

/** A warning as the server describes it. */
export type MailWarningView = {
    kind: 'log_only' | 'smtp_host_missing' | 'last_smtp_failure';
    text: string;
    at: number | null;
    failure: string | null;
    code: number | null;
};

/** What the server sends for the panel. */
export type MailPanelProps = { warnings: MailWarningView[]; testUrl: string; adminEmail: string };

/** Outcome of the last test mail, flashed by the server. */
type MailTestOutcome = { status: 'sent' | 'logged' | 'failed' | 'throttled'; message: string };

/** Flash key of the test-mail outcome (`MAIL_TEST_FLASH`). */
const MAIL_TEST_FLASH = 'gp247_mail_test';

/** The outcome flashed by the server, when there is one. */
export function flashedOutcome(flash: Readonly<Record<string, unknown>> | undefined): MailTestOutcome | null {
    const value = flash?.[MAIL_TEST_FLASH];
    if (typeof value !== 'object' || value === null) {
        return null;
    }
    const { status, message } = value as Record<string, unknown>;
    return typeof status === 'string' && typeof message === 'string' ? ({ status, message } as MailTestOutcome) : null;
}

/** Details of a failure warning: what failed, the server's code and when. */
function failureDetails(warning: MailWarningView): string | null {
    if (warning.kind !== 'last_smtp_failure') {
        return null;
    }
    const parts = [warning.failure, warning.code ? String(warning.code) : null];
    const when = warning.at ? new Date(warning.at * 1000).toLocaleString() : null;
    return [parts.filter(Boolean).join(' · '), when].filter(Boolean).join(' — ');
}

/** Warnings and test mail of the Email & SMTP tab; `dirty` is whether the form above has unsaved changes. */
export default function MailPanel({
    panel,
    dirty,
    canWrite,
}: {
    panel: MailPanelProps;
    dirty: boolean;
    canWrite: boolean;
}) {
    const t = useT();
    const page = usePage<{ errors: FieldErrors; flash?: Record<string, unknown> }>();
    const test = useForm({ to: panel.adminEmail });
    const outcome = flashedOutcome(page.flash);
    const testId = (element: string) => `admin-shell-config-mail-${element}`;
    const error = page.props.errors?.to;
    const send = (event: FormEvent) => {
        event.preventDefault();
        test.post(panel.testUrl, { preserveScroll: true });
    };

    return (
        <div className="space-y-6">
            {panel.warnings.length > 0 ? (
                <div
                    role="status"
                    className="space-y-2 rounded-md border border-amber-300 bg-amber-50 p-4 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-200"
                    data-testid={testId('warnings')}
                >
                    <p className="font-semibold">{t('admin.mail_warning.title')}</p>
                    <ul className="list-disc space-y-1 pl-5">
                        {panel.warnings.map((warning) => (
                            <li key={warning.kind} data-testid={testId(`warning-${warning.kind}`)}>
                                {warning.text}
                                {failureDetails(warning) ? (
                                    <span className="block text-xs opacity-80">{failureDetails(warning)}</span>
                                ) : null}
                            </li>
                        ))}
                    </ul>
                </div>
            ) : null}
            {canWrite ? (
                <Card title={t('admin.mail_test.title')} hint={t('admin.mail_test.hint')} testId={testId('test')}>
                    <form onSubmit={send} noValidate className="flex flex-col gap-3 md:flex-row md:items-end">
                        <div className="md:flex-1">
                            <FormField
                                id="mail-test-to"
                                label={t('admin.mail_test.to')}
                                error={error}
                                testId={testId('test-to')}
                            >
                                <Input
                                    id="mail-test-to"
                                    type="email"
                                    value={test.data.to}
                                    maxLength={150}
                                    invalid={Boolean(error)}
                                    describedById={describedBy('mail-test-to', null, error)}
                                    onChange={(value) => test.setData('to', value)}
                                    testId={testId('test-to')}
                                />
                            </FormField>
                        </div>
                        <Button
                            type="submit"
                            busy={test.processing}
                            disabled={dirty}
                            aria-describedby={dirty ? 'mail-test-save-first' : undefined}
                            testId={testId('test-send')}
                        >
                            {t('admin.mail_test.button')}
                        </Button>
                    </form>
                    {dirty ? (
                        <p
                            id="mail-test-save-first"
                            className="mt-2 text-xs text-gray-600 dark:text-gray-400"
                            data-testid={testId('test-save-first')}
                        >
                            {t('admin.mail_test.save_first')}
                        </p>
                    ) : null}
                    {outcome ? (
                        <p
                            role="status"
                            className={`mt-3 text-sm ${outcome.status === 'sent' ? 'text-green-700 dark:text-green-400' : 'text-red-700 dark:text-red-400'}`}
                            data-testid={testId('test-result')}
                            data-status={outcome.status}
                        >
                            {outcome.message}
                        </p>
                    ) : null}
                </Card>
            ) : null}
        </div>
    );
}
