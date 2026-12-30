/**
 * Categories (`shop::catalog/Categories`, US-SADM-002): the list beside a panel to add a category or edit the open
 * one — texts per language in tabs, the parent picked among the store's categories, image, top flag, status, sort.
 *
 * AI-DLC: unit shop-admin · story US-SADM-002
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-002
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { useForm } from '@inertiajs/react';
import { type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, SwitchBadge } from '@gp247-core/components/Card';
import { FormField, Input, Textarea, Toggle } from '@gp247-core/components/fields';
import { LanguageTabs, languageHasError, type TabLanguage } from '@gp247-core/components/LanguageTabs';
import { SearchableSelect } from '@gp247-core/components/SearchableSelect';
import { StorePicker } from '@gp247-core/components/StorePicker';
import { MediaPicker } from '@gp247-core/components/MediaPicker';
import { useT } from '@gp247-core/lib/i18n';
import { postedListState } from '@gp247-core/lib/list';
import { SeoPanel } from '@gp247-front/components/SeoPanel';
import { SeoTabs } from '@gp247-front/components/SeoTabs';
import { seoFormValue, type SeoPanelState } from '@gp247-front/components/seoPreview';
import { CatalogListScreen, type PanelArgs } from '../../catalog/CatalogListScreen';
import { switchValue, type ListScreenProps } from '../../catalog/listing';
import { parentOptions, type ParentChoice } from '../../catalog/tree';

/** Texts of a category in one language. */
type CategoryText = { name: string; keyword: string; description: string };

/** A category of the list (and of the panel, with its texts). */
type Category = {
    id: string;
    storeId: string;
    name: string;
    alias: string;
    image: string | null;
    parent: string | null;
    top: number;
    status: number;
    sort: number;
    descriptions?: Record<string, CategoryText>;
};

type CategoriesProps = ListScreenProps<Category> & {
    languages: TabLanguage[];
    parents: ParentChoice[];
    /** SEO panel state of the open category (blank for a new one). */
    seo: SeoPanelState | null;
    limits: { name: number; keyword: number; description: number; alias: number; image: number };
};

/** Categories page. */
export default function CategoriesPage(props: CategoriesProps) {
    const t = useT();
    return (
        <CatalogListScreen<Category>
            {...props}
            titleKey="admin.menu_titles.category"
            testPrefix="shop-admin-category"
            cell={(row, key) =>
                key === 'status' ? (
                    <SwitchBadge on={row.status === 1} label={t(row.status === 1 ? 'admin.on' : 'admin.off')} />
                ) : (
                    String(row[key as 'name' | 'alias' | 'sort'] ?? '')
                )
            }
            panel={(args) => (
                <CategoryForm key={args.record ? JSON.stringify(args.record) : 'new'} {...props} args={args} />
            )}
        />
    );
}

/** Add or edit panel of a category. */
function CategoryForm(props: CategoriesProps & { args: PanelArgs<Category> }) {
    const { args, languages, parents, limits, stores, seo } = props;
    const t = useT();
    const { record, url, canWrite, list, onClose, testId } = args;
    const prefix = record ? 'edit' : 'add';
    const emptyText: CategoryText = { name: '', keyword: '', description: '' };
    const form = useForm({
        alias: record?.alias ?? '',
        image: record?.image ?? '',
        parent: record?.parent ?? '',
        top: switchValue(record ? record.top === 1 : false),
        status: switchValue(record ? record.status === 1 : true),
        sort: String(record?.sort ?? 0),
        store_id: '',
        descriptions: Object.fromEntries(
            languages.map((language) => [language.code, { ...emptyText, ...record?.descriptions?.[language.code] }]),
        ) as Record<string, CategoryText>,
        seo: seoFormValue(
            seo,
            languages.map((language) => language.code),
        ),
    });
    const errors = form.errors as Partial<Record<string, string>>;
    const setText = (code: string, field: keyof CategoryText, value: string) =>
        form.setData('descriptions', {
            ...form.data.descriptions,
            [code]: { ...form.data.descriptions[code], [field]: value },
        });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({ ...data, list: postedListState(list) }));
        form.post(url, { preserveScroll: true, onSuccess: () => (record ? undefined : form.reset()) });
    };
    const id = (field: string) => testId(`${prefix}-${field}`);
    return (
        <Card
            title={record ? t('action.edit') : t('admin.category.add_new_title')}
            testId={testId(prefix)}
            actions={
                onClose ? (
                    <Button variant="ghost" onClick={onClose} testId={testId('edit-close')}>
                        {t('action.confirm_cancel')}
                    </Button>
                ) : null
            }
        >
            <form onSubmit={submit} noValidate className="space-y-4">
                {!record && stores ? (
                    <StorePicker
                        label={t('admin.catalog.choose_store')}
                        stores={stores}
                        value={form.data.store_id}
                        error={errors.store_id}
                        onChange={(value) => form.setData('store_id', value)}
                        testId={testId('add-store')}
                    />
                ) : null}
                <SeoTabs
                    errors={errors}
                    testId={testId(prefix)}
                    seo={
                        <SeoPanel
                            value={form.data.seo}
                            onChange={(next) => form.setData('seo', next)}
                            languages={languages}
                            urls={seo?.urls}
                            errors={errors}
                            own={(code) => ({
                                title: form.data.descriptions[code]?.name ?? '',
                                description: form.data.descriptions[code]?.description ?? '',
                            })}
                            disabled={!canWrite}
                        />
                    }
                >
                    <LanguageTabs
                        languages={languages}
                        hasError={(code) => languageHasError(errors, 'descriptions', code)}
                        testId={id('languages')}
                    >
                        {(code) => (
                            <>
                                {(['name', 'keyword'] as const).map((field) => (
                                    <FormField
                                        key={field}
                                        id={id(`${code}-${field}`)}
                                        label={t(field === 'name' ? 'admin.category.title' : 'admin.category.keyword')}
                                        error={errors[`descriptions.${code}.${field}`]}
                                        testId={id(`${code}-${field}`)}
                                    >
                                        <Input
                                            id={id(`${code}-${field}`)}
                                            value={form.data.descriptions[code]?.[field] ?? ''}
                                            maxLength={limits[field]}
                                            disabled={!canWrite}
                                            invalid={Boolean(errors[`descriptions.${code}.${field}`])}
                                            onChange={(value) => setText(code, field, value)}
                                            testId={id(`${code}-${field}`)}
                                        />
                                    </FormField>
                                ))}
                                <FormField
                                    id={id(`${code}-description`)}
                                    label={t('admin.category.description')}
                                    error={errors[`descriptions.${code}.description`]}
                                    testId={id(`${code}-description`)}
                                >
                                    <Textarea
                                        id={id(`${code}-description`)}
                                        value={form.data.descriptions[code]?.description ?? ''}
                                        maxLength={limits.description}
                                        disabled={!canWrite}
                                        invalid={Boolean(errors[`descriptions.${code}.description`])}
                                        onChange={(value) => setText(code, 'description', value)}
                                        testId={id(`${code}-description`)}
                                    />
                                </FormField>
                            </>
                        )}
                    </LanguageTabs>
                    <FormField
                        id={id('alias')}
                        label={t('admin.catalog.alias')}
                        hint={t('admin.category.alias_validate')}
                        error={errors.alias}
                        testId={id('alias')}
                    >
                        <Input
                            id={id('alias')}
                            value={form.data.alias}
                            maxLength={limits.alias}
                            disabled={!canWrite}
                            invalid={Boolean(errors.alias)}
                            onChange={(value) => form.setData('alias', value)}
                            testId={id('alias')}
                        />
                    </FormField>
                    <FormField
                        id={id('parent')}
                        label={t('admin.category.parent')}
                        error={errors.parent}
                        testId={id('parent')}
                    >
                        <SearchableSelect
                            id={id('parent')}
                            value={form.data.parent}
                            options={parentOptions(
                                // WHY: a new category of another store may only sit under that store's categories.
                                !record && stores
                                    ? parents.filter((parent) => parent.storeId === form.data.store_id)
                                    : parents,
                                record?.id ?? null,
                            )}
                            emptyLabel={t('admin.catalog.top_level')}
                            filterPlaceholder={t('admin.catalog.filter')}
                            disabled={!canWrite}
                            invalid={Boolean(errors.parent)}
                            onChange={(value) => form.setData('parent', value)}
                            testId={id('parent')}
                        />
                    </FormField>
                    <MediaPicker
                        category="category"
                        store={record?.storeId ?? form.data.store_id}
                        awaitingStore={!record && Boolean(stores) && !form.data.store_id}
                        hint={t('admin.catalog.image_hint')}
                        id={id('image-input')}
                        label={t('admin.category.image')}
                        value={form.data.image}
                        error={errors.image}
                        maxLength={limits.image}
                        disabled={!canWrite}
                        onChange={(value) => form.setData('image', value)}
                        testId={id('image')}
                    />
                    <FormField id={id('sort')} label={t('admin.category.sort')} error={errors.sort} testId={id('sort')}>
                        <Input
                            id={id('sort')}
                            value={form.data.sort}
                            inputMode="numeric"
                            disabled={!canWrite}
                            invalid={Boolean(errors.sort)}
                            onChange={(value) => form.setData('sort', value)}
                            testId={id('sort')}
                        />
                    </FormField>
                    {(['top', 'status'] as const).map((field) => (
                        <div key={field} className="flex items-center gap-3">
                            <Toggle
                                id={id(field)}
                                checked={form.data[field] === '1'}
                                label={t(`admin.category.${field}`)}
                                disabled={!canWrite}
                                onChange={(on) => form.setData(field, switchValue(on))}
                                testId={id(field)}
                            />
                            <span className="text-sm">{t(`admin.category.${field}`)}</span>
                        </div>
                    ))}
                </SeoTabs>
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={id('submit')}>
                            {record ? t('action.save') : t('action.add')}
                        </Button>
                    </div>
                ) : null}
            </form>
        </Card>
    );
}
