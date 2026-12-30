/**
 * Customize theme (`front::theme/Index`, US-FADM-template-customize-entry, US-FADM-005): one card per installed
 * template with what it lets the owner change. The store's template is first, marked in use and opens its
 * settings; another template can be made the store's template (ADR-front-admin-store-template-selection), unless it is
 * switched off.
 *
 * AI-DLC: unit front-admin · story US-FADM-template-customize-entry
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-template-customize-entry
 * @aidlc-story US-FADM-005
 * @aidlc-adr ADR-front-admin-store-template-selection
 */

import { Link, router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Badge, Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';

/** A template card. */
type ThemeCard = {
    key: string;
    name: string;
    version: string;
    image: string | null;
    inUse: boolean;
    capability: 'settings' | 'none' | 'disabled';
};

/** What the card says about a template. */
const CAPABILITY_LABELS: Record<ThemeCard['capability'], string> = {
    settings: 'admin.template.customize_has_settings',
    none: 'admin.template.customize_no_settings',
    disabled: 'admin.template.customize_disabled',
};

/** Theme page. */
export default function ThemesPage({ templates }: { templates: ThemeCard[] }) {
    const t = useT();
    const [switching, setSwitching] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const base = window.location.pathname;
    const switchTo = (key: string) =>
        router.post(
            `${base}/${key}/use`,
            {},
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => {
                    setBusy(false);
                    setSwitching(null);
                },
            },
        );
    return (
        <AdminLayout titleKey="admin.menu_titles.template_customize">
            <Card title={t('admin.menu_titles.template_customize')} testId="front-admin-theme-list">
                <p className="mb-4 text-sm text-gray-600 dark:text-gray-300">{t('admin.template.customize_intro')}</p>
                {templates.length === 0 ? (
                    <EmptyState
                        message={t('admin.front_admin.theme.none_installed')}
                        testId="front-admin-theme-empty"
                    />
                ) : (
                    <ul className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                        {templates.map((template) => (
                            <li
                                key={template.key}
                                className={`rounded-lg border p-4 ${template.inUse ? 'border-brand-500' : 'border-gray-200 dark:border-gray-700'}`}
                                data-testid={`front-admin-theme-card-${template.key}`}
                            >
                                {template.image ? (
                                    <img
                                        src={template.image}
                                        alt=""
                                        className="mb-3 h-32 w-full rounded object-cover"
                                    />
                                ) : null}
                                <div className="flex items-center justify-between gap-2">
                                    <strong>{template.name}</strong>
                                    <span className="text-xs text-gray-500 dark:text-gray-400">
                                        {template.key} · {template.version}
                                    </span>
                                </div>
                                <div className="mt-2 flex flex-wrap gap-2 text-xs">
                                    {template.inUse ? (
                                        <Badge tone="done" testId="front-admin-theme-in-use">
                                            {t('admin.template.customize_in_use')}
                                        </Badge>
                                    ) : null}
                                    <Badge tone="idle">{t(CAPABILITY_LABELS[template.capability])}</Badge>
                                </div>
                                <div className="mt-3 flex gap-2">
                                    {template.inUse && template.capability === 'settings' ? (
                                        <Link
                                            href={`${base}/${template.key}`}
                                            className="inline-flex min-h-6 items-center text-sm font-medium text-brand-700 hover:underline dark:text-brand-300"
                                            data-testid="front-admin-theme-open"
                                        >
                                            {t('admin.template.customize_open')}
                                        </Link>
                                    ) : null}
                                    {template.inUse || template.capability === 'disabled' ? null : (
                                        <Button
                                            variant="secondary"
                                            onClick={() => setSwitching(template.key)}
                                            testId={`front-admin-theme-use-${template.key}`}
                                        >
                                            {t('admin.front_admin.theme.use')}
                                        </Button>
                                    )}
                                </div>
                            </li>
                        ))}
                    </ul>
                )}
            </Card>
            <ConfirmDialog
                open={switching !== null}
                message={t('admin.front_admin.theme.use_confirm', { name: switching ?? '' })}
                confirmLabel={t('admin.front_admin.theme.use')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() => switching && !busy && switchTo(switching)}
                onCancel={() => setSwitching(null)}
                testId="front-admin-theme-use-dialog"
            />
        </AdminLayout>
    );
}
