/**
 * "Sitemap.xml" screen (`front::seo/SitemapSettings`): which sources the store's sitemap lists (pages, products,
 * categories, brands, plugins — read from the registry), the aliases kept out of it, and the rebuild button.
 *
 * AI-DLC: unit seo · story US-SEO-004
 * @aidlc-unit seo
 * @aidlc-story US-SEO-004
 * @aidlc-adr ADR-seo-sitemap-build
 */

import { router, useForm } from '@inertiajs/react';
import { type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { FormField, Textarea, Toggle } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';

type SourceField = { key: string; label: string; enabled: boolean };

type SitemapProps = {
    sources: SourceField[];
    excludeAliases: string;
    sitemapUrl: string;
    limits: { exclude: number };
};

/** The screen. */
export default function SeoSitemapSettingsPage({ sources, excludeAliases, sitemapUrl, limits }: SitemapProps) {
    const t = useT();
    const form = useForm<{ enabled_sources: string[]; exclude_aliases: string }>({
        enabled_sources: sources.filter((source) => source.enabled).map((source) => source.key),
        exclude_aliases: excludeAliases,
    });
    const errors = form.errors as Partial<Record<string, string>>;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(window.location.pathname, { preserveScroll: true });
    };
    const toggle = (key: string, on: boolean) =>
        form.setData(
            'enabled_sources',
            on ? [...form.data.enabled_sources, key] : form.data.enabled_sources.filter((entry) => entry !== key),
        );
    return (
        <AdminLayout titleKey="admin.menu_titles.seo_sitemap_settings">
            <Card
                title={t('admin.menu_titles.seo_sitemap_settings')}
                hint={sitemapUrl}
                actions={
                    <Button
                        type="button"
                        variant="secondary"
                        onClick={() => router.post(`${window.location.pathname}/rebuild`, {}, { preserveScroll: true })}
                        testId="seo-sitemap-rebuild"
                    >
                        {t('admin.seo.rebuild_sitemap')}
                    </Button>
                }
                testId="seo-sitemap-settings"
            >
                <form onSubmit={submit} noValidate className="space-y-4">
                    <fieldset className="space-y-2">
                        <legend className="text-sm font-medium text-gray-900 dark:text-gray-100">
                            {t('admin.seo.sitemap_sources')}
                        </legend>
                        {sources.map((source) => (
                            <label
                                key={source.key}
                                className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200"
                            >
                                <Toggle
                                    id={`seo-sitemap-source-${source.key}`}
                                    checked={form.data.enabled_sources.includes(source.key)}
                                    label={t(source.label)}
                                    onChange={(next) => toggle(source.key, next)}
                                    testId={`seo-sitemap-source-${source.key}`}
                                />
                                {t(source.label)}
                            </label>
                        ))}
                    </fieldset>
                    <FormField
                        id="seo-sitemap-exclude"
                        label={t('admin.seo.exclude_aliases')}
                        hint={t('admin.seo.exclude_aliases_help')}
                        error={errors.exclude_aliases}
                        testId="seo-sitemap-exclude"
                    >
                        <Textarea
                            id="seo-sitemap-exclude"
                            value={form.data.exclude_aliases}
                            maxLength={limits.exclude}
                            rows={5}
                            invalid={Boolean(errors.exclude_aliases)}
                            onChange={(next) => form.setData('exclude_aliases', next)}
                            testId="seo-sitemap-exclude"
                        />
                    </FormField>
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId="seo-sitemap-save">
                            {t('action.save')}
                        </Button>
                    </div>
                </form>
            </Card>
        </AdminLayout>
    );
}
