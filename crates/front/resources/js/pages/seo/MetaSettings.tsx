/**
 * "Meta & JSON-LD" screen (`front::seo/MetaSettings`): robots.txt, the JSON-LD switch, search-engine verification
 * codes, one title template per content type, and IndexNow (switch, key, new key) of the administrator's store.
 *
 * AI-DLC: unit seo · story US-SEO-site-verification
 * @aidlc-unit seo
 * @aidlc-story US-SEO-004
 * @aidlc-story US-SEO-site-verification
 * @aidlc-story US-SEO-title-template
 * @aidlc-story US-SEO-indexnow
 * @aidlc-adr ADR-seo-admin-panel-integration
 */

import { Link, router, useForm } from '@inertiajs/react';
import { type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { FormField, Input, Textarea, Toggle } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';

type TemplateField = { kind: string; label: string; value: string };

type MetaProps = {
    robotsTxt: string;
    jsonldEnabled: boolean;
    verifyGoogle: string;
    verifyBing: string;
    titleTemplates: TemplateField[];
    indexNow: { enabled: boolean; key: string };
    limits: { robots: number; template: number };
    /** `null` for an administrator who may not open the website information. */
    storeInfoUrl: string | null;
};

type MetaForm = {
    robots_txt: string;
    jsonld_enabled: boolean;
    verify_google: string;
    verify_bing: string;
    title_templates: { kind: string; value: string }[];
};

/** The screen. */
export default function SeoMetaSettingsPage(props: MetaProps) {
    const t = useT();
    const form = useForm<MetaForm>({
        robots_txt: props.robotsTxt,
        jsonld_enabled: props.jsonldEnabled,
        verify_google: props.verifyGoogle,
        verify_bing: props.verifyBing,
        title_templates: props.titleTemplates.map(({ kind, value }) => ({ kind, value })),
    });
    const errors = form.errors as Partial<Record<string, string>>;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(window.location.pathname, { preserveScroll: true });
    };
    const setTemplate = (kind: string, value: string) =>
        form.setData(
            'title_templates',
            form.data.title_templates.map((entry) => (entry.kind === kind ? { kind, value } : entry)),
        );
    const indexNow = (body: { enabled: boolean; regenerate?: boolean }) =>
        router.post(`${window.location.pathname}/indexnow`, body, { preserveScroll: true });
    return (
        <AdminLayout titleKey="admin.menu_titles.seo_meta_settings">
            <div className="space-y-6">
                <Card title={t('admin.menu_titles.seo_meta_settings')} testId="seo-meta-settings">
                    <form onSubmit={submit} noValidate className="space-y-4">
                        <FormField
                            id="seo-meta-robots"
                            label="robots.txt"
                            hint={t('admin.seo.robots_txt_help')}
                            error={errors.robots_txt}
                            testId="seo-meta-robots"
                        >
                            <Textarea
                                id="seo-meta-robots"
                                value={form.data.robots_txt}
                                maxLength={props.limits.robots}
                                rows={6}
                                invalid={Boolean(errors.robots_txt)}
                                onChange={(next) => form.setData('robots_txt', next)}
                                testId="seo-meta-robots"
                            />
                        </FormField>
                        <label className="flex items-center gap-2 text-sm wrap-anywhere text-gray-800 dark:text-gray-200">
                            <Toggle
                                id="seo-meta-jsonld"
                                checked={form.data.jsonld_enabled}
                                label={t('admin.seo.jsonld_enabled')}
                                onChange={(next) => form.setData('jsonld_enabled', next)}
                                testId="seo-meta-jsonld"
                            />
                            {t('admin.seo.jsonld_enabled')}
                        </label>
                        {props.storeInfoUrl ? (
                            <p className="text-sm text-gray-600 dark:text-gray-300">
                                <Link
                                    href={props.storeInfoUrl}
                                    className="font-medium text-brand-700 hover:underline dark:text-brand-300"
                                    data-testid="seo-meta-store-info"
                                >
                                    {t('admin.menu_titles.store_info')}
                                </Link>
                            </p>
                        ) : null}
                        <FormField
                            id="seo-meta-verify-google"
                            label={t('admin.seo.verify_google')}
                            hint={t('admin.seo.verify_help')}
                            error={errors.verify_google}
                            testId="seo-meta-verify-google"
                        >
                            <Input
                                id="seo-meta-verify-google"
                                value={form.data.verify_google}
                                maxLength={1000}
                                invalid={Boolean(errors.verify_google)}
                                onChange={(next) => form.setData('verify_google', next)}
                                testId="seo-meta-verify-google"
                            />
                        </FormField>
                        <FormField
                            id="seo-meta-verify-bing"
                            label={t('admin.seo.verify_bing')}
                            hint={t('admin.seo.verify_help')}
                            error={errors.verify_bing}
                            testId="seo-meta-verify-bing"
                        >
                            <Input
                                id="seo-meta-verify-bing"
                                value={form.data.verify_bing}
                                maxLength={1000}
                                invalid={Boolean(errors.verify_bing)}
                                onChange={(next) => form.setData('verify_bing', next)}
                                testId="seo-meta-verify-bing"
                            />
                        </FormField>
                        {props.titleTemplates.map((template) => {
                            const id = `seo-meta-title-template-${template.kind}`;
                            const error = errors[`title_templates.${template.kind}`];
                            const value =
                                form.data.title_templates.find((entry) => entry.kind === template.kind)?.value ?? '';
                            return (
                                <FormField
                                    key={template.kind}
                                    id={id}
                                    label={`${t('admin.seo.title_template')} — ${t(template.label)}`}
                                    hint={t('admin.seo.title_template_explain')}
                                    error={error}
                                    testId={id}
                                >
                                    <Input
                                        id={id}
                                        value={value}
                                        maxLength={props.limits.template}
                                        placeholder="{title} | {site}"
                                        invalid={Boolean(error)}
                                        onChange={(next) => setTemplate(template.kind, next)}
                                        testId={id}
                                    />
                                </FormField>
                            );
                        })}
                        <div className="flex justify-end">
                            <Button type="submit" busy={form.processing} testId="seo-meta-save">
                                {t('action.save')}
                            </Button>
                        </div>
                    </form>
                </Card>
                <Card title="IndexNow" hint={t('admin.seo.indexnow_explain')} testId="seo-indexnow">
                    <div className="space-y-3">
                        <label className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
                            <Toggle
                                id="seo-indexnow-switch"
                                checked={props.indexNow.enabled}
                                label={t('admin.seo.indexnow_enabled')}
                                onChange={(next) => indexNow({ enabled: next })}
                                testId="seo-indexnow-switch"
                            />
                            {t('admin.seo.indexnow_enabled')}
                        </label>
                        {props.indexNow.key ? (
                            <p className="text-sm text-gray-700 dark:text-gray-300">
                                {t('admin.seo.indexnow_key')}:{' '}
                                <code data-testid="seo-indexnow-key">{props.indexNow.key}</code>
                            </p>
                        ) : null}
                        <Button
                            type="button"
                            variant="secondary"
                            onClick={() => indexNow({ enabled: props.indexNow.enabled, regenerate: true })}
                            testId="seo-indexnow-regenerate"
                        >
                            {t('admin.seo.indexnow_regenerate')}
                        </Button>
                    </div>
                </Card>
            </div>
        </AdminLayout>
    );
}
