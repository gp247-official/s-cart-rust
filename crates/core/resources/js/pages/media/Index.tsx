/**
 * Media library (`core::media/Index`): the files of the site by category.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-media-manager
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-media-manager
 * @aidlc-adr ADR-admin-shell-media-manager
 */

import { useState } from 'react';
import { Card } from '../../components/Card';
import { FormField, Select } from '../../components/fields';
import { MediaBrowser } from '../../components/media/MediaBrowser';
import AdminLayout from '../../layouts/AdminLayout';
import { useT } from '../../lib/i18n';

type MediaPageProps = {
    /** Categories of the site; `label` is a translation key. */
    categories: { key: string; label: string }[];
    maxMb: number;
};

/** The screen. */
export default function MediaPage({ categories, maxMb }: MediaPageProps) {
    const t = useT();
    const [category, setCategory] = useState(categories[0]?.key ?? '');
    return (
        <AdminLayout titleKey="admin.file_manager">
            <Card testId="admin-shell-media">
                <p className="mb-4 text-sm text-gray-500 dark:text-gray-400">{t('admin.media.hint', { mb: maxMb })}</p>
                <div className="mb-4 max-w-xs">
                    <FormField
                        id="admin-shell-media-category"
                        label={t('admin.media.category_label')}
                        testId="admin-shell-media-category"
                    >
                        <Select
                            id="admin-shell-media-category"
                            value={category}
                            options={categories.map((entry) => ({ value: entry.key, label: t(entry.label) }))}
                            onChange={setCategory}
                            testId="admin-shell-media-category"
                        />
                    </FormField>
                </div>
                {category ? (
                    <MediaBrowser key={category} category={category} testId="admin-shell-media-browser" />
                ) : null}
            </Card>
        </AdminLayout>
    );
}
