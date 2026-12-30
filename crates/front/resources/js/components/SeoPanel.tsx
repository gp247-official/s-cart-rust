/**
 * SEO panel shared by the edit screens of contents with a public address (pages, products, categories, brands,
 * plugin contents): a title, a description and a canonical URL per language, a share image, the noindex / nofollow
 * switches and a search-result preview updated as the administrator types. Empty fields mean "as before"; the
 * values are posted under `seo` with the form and saved with the content (ADR-seo-admin-panel-integration).
 *
 * AI-DLC: unit seo · story US-SEO-content-meta
 * @aidlc-unit seo
 * @aidlc-story US-SEO-content-meta
 * @aidlc-story US-SEO-content-index-control
 * @aidlc-adr ADR-seo-admin-panel-integration
 */

import { FormField, Input, Textarea, Toggle } from '@gp247-core/components/fields';
import { LanguageTabs, languageHasError } from '@gp247-core/components/LanguageTabs';
import { useT } from '@gp247-core/lib/i18n';
import { type SeoPanelValue, type SeoText, seoPreview, seoWarning } from './seoPreview';

type SeoPanelProps = {
    value: SeoPanelValue;
    onChange: (value: SeoPanelValue) => void;
    languages: { code: string; name: string }[];
    /** Field errors of the form (`seo.desc.vi.canonical`…). */
    errors: Partial<Record<string, string>>;
    /** The content's own title and description in `code`, for the preview. */
    own: (code: string) => { title: string; description: string };
    /** Public address of the saved content by language code (absent for a new content). */
    urls?: Record<string, string>;
    limits?: { title: number; description: number; url: number; image: number };
    disabled?: boolean;
};

const LIMITS = { title: 255, description: 500, url: 500, image: 255 };

/** The panel. */
export function SeoPanel({
    value,
    onChange,
    languages,
    errors,
    own,
    urls = {},
    limits = LIMITS,
    disabled = false,
}: SeoPanelProps) {
    const t = useT();
    const text = (code: string): SeoText =>
        value.desc.find((entry) => entry.lang === code) ?? { lang: code, title: '', description: '', canonical: '' };
    const setText = (code: string, patch: Partial<SeoText>) => {
        const others = value.desc.filter((entry) => entry.lang !== code);
        onChange({ ...value, desc: [...others, { ...text(code), ...patch }] });
    };
    const warning = seoWarning(value, urls);
    return (
        <section aria-label={t('admin.seo.panel_title')} className="space-y-4" data-testid="seo-panel">
            <p className="text-sm text-gray-500 dark:text-gray-400">{t('admin.seo.panel_help')}</p>
            <div className="space-y-4">
                <LanguageTabs
                    languages={languages}
                    hasError={(code) => languageHasError(errors, 'seo.desc', code)}
                    testId="seo-panel-languages"
                >
                    {(code) => {
                        const current = text(code);
                        const preview = seoPreview(current, own(code));
                        const url = current.canonical.trim() || urls[code];
                        const field = (name: string) => `seo.desc.${code}.${name}`;
                        return (
                            <div className="space-y-4 pt-4">
                                <FormField
                                    id={`seo-title-${code}`}
                                    label={t('admin.seo.seo_title')}
                                    error={errors[field('title')]}
                                    testId={`seo-title-${code}`}
                                >
                                    <Input
                                        id={`seo-title-${code}`}
                                        value={current.title}
                                        maxLength={limits.title}
                                        disabled={disabled}
                                        invalid={Boolean(errors[field('title')])}
                                        onChange={(next) => setText(code, { title: next })}
                                        testId={`seo-title-${code}`}
                                    />
                                </FormField>
                                <FormField
                                    id={`seo-description-${code}`}
                                    label={t('admin.seo.seo_description')}
                                    error={errors[field('description')]}
                                    testId={`seo-description-${code}`}
                                >
                                    <Textarea
                                        id={`seo-description-${code}`}
                                        value={current.description}
                                        maxLength={limits.description}
                                        rows={3}
                                        disabled={disabled}
                                        invalid={Boolean(errors[field('description')])}
                                        onChange={(next) => setText(code, { description: next })}
                                        testId={`seo-description-${code}`}
                                    />
                                </FormField>
                                <FormField
                                    id={`seo-canonical-${code}`}
                                    label={t('admin.seo.canonical')}
                                    hint={t('admin.seo.canonical_help')}
                                    error={errors[field('canonical')]}
                                    testId={`seo-canonical-${code}`}
                                >
                                    <Input
                                        id={`seo-canonical-${code}`}
                                        value={current.canonical}
                                        maxLength={limits.url}
                                        inputMode="url"
                                        placeholder="https://"
                                        disabled={disabled}
                                        invalid={Boolean(errors[field('canonical')])}
                                        onChange={(next) => setText(code, { canonical: next })}
                                        testId={`seo-canonical-${code}`}
                                    />
                                </FormField>
                                <div
                                    className="rounded border border-gray-200 p-3 dark:border-gray-700"
                                    data-testid="seo-preview"
                                >
                                    <p className="text-xs text-gray-500 dark:text-gray-400">{t('admin.seo.preview')}</p>
                                    <p className="truncate text-base text-brand-700 dark:text-brand-300">
                                        {preview.title}
                                    </p>
                                    {url ? (
                                        <p
                                            className="truncate text-xs text-green-700 dark:text-green-400"
                                            data-testid="seo-preview-url"
                                        >
                                            {url}
                                        </p>
                                    ) : null}
                                    <p className="text-sm text-gray-700 dark:text-gray-300">{preview.description}</p>
                                </div>
                            </div>
                        );
                    }}
                </LanguageTabs>
                <FormField
                    id="seo-og-image"
                    label={t('admin.seo.og_image')}
                    hint={t('admin.seo.og_image_help')}
                    error={errors['seo.og_image']}
                    testId="seo-og-image"
                >
                    <Input
                        id="seo-og-image"
                        value={value.og_image}
                        maxLength={limits.image}
                        disabled={disabled}
                        invalid={Boolean(errors['seo.og_image'])}
                        onChange={(next) => onChange({ ...value, og_image: next })}
                        testId="seo-og-image"
                    />
                </FormField>
                <div className="flex flex-wrap gap-6">
                    <label className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
                        <Toggle
                            id="seo-noindex"
                            checked={value.noindex}
                            label={t('admin.seo.noindex')}
                            disabled={disabled}
                            onChange={(next) => onChange({ ...value, noindex: next })}
                            testId="seo-noindex"
                        />
                        {t('admin.seo.noindex')}
                    </label>
                    <label className="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
                        <Toggle
                            id="seo-nofollow"
                            checked={value.nofollow}
                            label={t('admin.seo.nofollow')}
                            disabled={disabled}
                            onChange={(next) => onChange({ ...value, nofollow: next })}
                            testId="seo-nofollow"
                        />
                        {t('admin.seo.nofollow')}
                    </label>
                </div>
                {warning ? (
                    <p
                        role="alert"
                        className="rounded bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-900/30 dark:text-amber-100"
                        data-testid="seo-panel-warning"
                    >
                        {t(warning === 'noindex' ? 'admin.seo.noindex_warning' : 'admin.seo.canonical_warning')}
                    </p>
                ) : null}
            </div>
        </section>
    );
}
