/**
 * "SEO check" screen (`front::seo/Audit`): the last result of the store's check in two groups — to fix, to review —
 * each finding with its count and up to twenty examples linking to the edit screen; a button running the check
 * again on the queue, and the clean-up of SEO rows whose content is gone.
 *
 * AI-DLC: unit seo · story US-SEO-audit
 * @aidlc-unit seo
 * @aidlc-story US-SEO-audit
 * @aidlc-adr ADR-seo-audit-and-health
 */

import { Link, router, usePage } from '@inertiajs/react';
import { Button } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';
import { adminUrl, type AdminSharedProps } from '@gp247-core/lib/types';

type Example = { kind: string; id: string; label: string; url: string; note: string | null };

type Finding = { code: string; level: string; count: number; examples: Example[]; label: string };

type AuditProps = {
    checkedAt: string | null;
    complete: boolean;
    toFix: Finding[];
    toReview: Finding[];
    running: boolean;
};

/** A group of findings. */
function Findings({ title, findings, testId }: { title: string; findings: Finding[]; testId: string }) {
    const t = useT();
    const { adminPrefix } = usePage<AdminSharedProps>().props.app;
    if (findings.length === 0) {
        return null;
    }
    return (
        <Card title={title} testId={testId}>
            <ul className="space-y-4">
                {findings.map((finding) => (
                    <li key={finding.code} data-testid={`seo-audit-finding-${finding.code}`}>
                        <p className="font-medium text-gray-900 dark:text-gray-100">
                            {t(finding.label)}{' '}
                            <span className="text-gray-500 dark:text-gray-400" data-testid="seo-audit-count">
                                ({finding.count})
                            </span>
                        </p>
                        {finding.examples.length > 0 ? (
                            <ul className="mt-1 list-disc space-y-1 pl-5 text-sm text-gray-700 dark:text-gray-300">
                                {finding.examples.map((example) => (
                                    <li key={`${example.kind}-${example.id}`}>
                                        {example.url ? (
                                            <Link
                                                href={adminUrl(`/${example.url}`, adminPrefix)}
                                                className="text-brand-700 underline dark:text-brand-300"
                                                data-testid="seo-audit-example-link"
                                            >
                                                {example.label || example.id}
                                            </Link>
                                        ) : (
                                            example.label || example.id
                                        )}
                                        {example.note ? ` — ${example.note}` : ''}
                                    </li>
                                ))}
                            </ul>
                        ) : null}
                    </li>
                ))}
            </ul>
        </Card>
    );
}

/** The screen. */
export default function SeoAuditPage({ checkedAt, complete, toFix, toReview, running }: AuditProps) {
    const t = useT();
    const base = window.location.pathname;
    const hasOrphans = [...toFix, ...toReview].some((finding) => finding.code === 'orphan_seo_rows');
    return (
        <AdminLayout titleKey="admin.menu_titles.seo_audit">
            <div className="space-y-6">
                <Card
                    title={t('admin.menu_titles.seo_audit')}
                    actions={
                        <div className="flex gap-2">
                            {hasOrphans ? (
                                <Button
                                    variant="secondary"
                                    onClick={() => router.post(`${base}/clean`, {}, { preserveScroll: true })}
                                    testId="seo-audit-clean-orphans"
                                >
                                    {t('admin.seo_audit.clean')}
                                </Button>
                            ) : null}
                            <Button
                                disabled={running}
                                onClick={() => router.post(`${base}/run`, {}, { preserveScroll: true })}
                                testId="seo-audit-run"
                            >
                                {t(running ? 'admin.seo_audit.running' : 'admin.seo_audit.run')}
                            </Button>
                        </div>
                    }
                    testId="seo-audit-summary"
                >
                    <p className="text-sm text-gray-600 dark:text-gray-300" data-testid="seo-audit-checked-at">
                        {checkedAt ? `${t('admin.seo_audit.checked_at')}: ${checkedAt}` : t('admin.seo_audit.never')}
                    </p>
                    {!complete ? (
                        <p
                            role="alert"
                            className="text-sm text-amber-800 dark:text-amber-200"
                            data-testid="seo-audit-partial"
                        >
                            {t('admin.seo_audit.partial')}
                        </p>
                    ) : null}
                    {checkedAt && toFix.length === 0 && toReview.length === 0 ? (
                        <EmptyState message={t('admin.seo_audit.none')} testId="seo-audit-all-good" />
                    ) : null}
                </Card>
                <Findings title={t('admin.seo_audit.level_fix')} findings={toFix} testId="seo-audit-to-fix" />
                <Findings title={t('admin.seo_audit.level_review')} findings={toReview} testId="seo-audit-to-review" />
            </div>
        </AdminLayout>
    );
}
