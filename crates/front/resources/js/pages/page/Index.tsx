/**
 * Pages (`front::page/Index`, US-FADM-002, US-FADM-page-duplicate): static pages beside a panel with one tab per
 * active language, and the duplicate of a saved page from its row or from the open page.
 *
 * AI-DLC: unit front-admin · story US-FADM-002
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-002
 * @aidlc-story US-FADM-page-duplicate
 * @aidlc-story US-FADM-store-content-assignment
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { FormField, Input, Textarea, Toggle } from '@gp247-core/components/fields';
import { MediaPicker } from '@gp247-core/components/MediaPicker';
import { RichEditor } from '@gp247-core/components/RichEditor';
import { LanguageTabs, languageHasError, type TabLanguage } from '@gp247-core/components/LanguageTabs';
import { useCan } from '@gp247-core/lib/can';
import { useT } from '@gp247-core/lib/i18n';
import { storeOfFolder } from '@gp247-core/lib/media';
import { postedListState, type ListState } from '@gp247-core/lib/list';
import { ContentPanel, ContentScreen, useContentForm, type PanelArgs } from '../../components/ContentScreen';
import { SeoPanel } from '../../components/SeoPanel';
import { SeoTabs } from '../../components/SeoTabs';
import { seoFormValue, type SeoPanelState } from '../../components/seoPreview';
import { switchValue, type ListScreenProps } from '../../components/listing';

/** A page of the list. */
type PageRow = { id: string; image: string | null; alias: string; status: number; title: string | null };

/** One language of a page. */
type Description = {
    lang: string;
    name: string | null;
    keyword: string | null;
    description: string | null;
    content: string | null;
};

/** A page as the panel opens it. */
type PageRecord = PageRow & { descriptions: Description[] };

type PagesProps = ListScreenProps<PageRow, PageRecord> & {
    languages: TabLanguage[];
    imageFolder: string | null;
    /** SEO panel state of the open page (blank for a new one). */
    seo: SeoPanelState | null;
    limits: { alias: number; title: number; keyword: number; description: number };
};

/** Asks for confirmation, then duplicates the saved page `id`. */
function DuplicateButton({ id, list, testId }: { id: string; list: ListState; testId: string }) {
    const t = useT();
    const [confirming, setConfirming] = useState(false);
    const [busy, setBusy] = useState(false);
    const run = () =>
        router.post(
            `${window.location.pathname}/${id}/duplicate`,
            { list: postedListState(list) },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => {
                    setBusy(false);
                    setConfirming(false);
                },
            },
        );
    return (
        <>
            <Button variant="secondary" size="sm" onClick={() => setConfirming(true)} testId={testId}>
                {t('admin.page.duplicate')}
            </Button>
            <ConfirmDialog
                open={confirming}
                message={t('admin.page.duplicate_confirm')}
                confirmLabel={t('admin.page.duplicate')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() => !busy && run()}
                onCancel={() => setConfirming(false)}
                testId={`${testId}-dialog`}
            />
        </>
    );
}

/** Add / edit panel of a page. */
function PagePanel({ args, props }: { args: PagePanelArgs; props: PagesProps }) {
    const t = useT();
    const record = args.record;
    const written = (lang: string) => record?.descriptions.find((d) => d.lang === lang);
    const { form, submit, errors } = useContentForm(
        {
            alias: record?.alias ?? '',
            image: record?.image ?? '',
            status: switchValue(record ? record.status === 1 : true),
            descriptions: props.languages.map((language) => ({
                lang: language.code,
                name: written(language.code)?.name ?? '',
                keyword: written(language.code)?.keyword ?? '',
                description: written(language.code)?.description ?? '',
                content: written(language.code)?.content ?? '',
            })),
            seo: seoFormValue(
                props.seo,
                props.languages.map((language) => language.code),
            ),
            store_id: '',
        },
        args as PanelArgs<unknown>,
    );
    const prefix = record ? 'edit' : 'add';
    const id = (field: string) => args.testId(`${prefix}-${field}`);
    const imageStore = storeOfFolder(props.imageFolder) || form.data.store_id;
    const awaitingStore = !record && Boolean(props.stores) && !form.data.store_id;
    const setDescription = (index: number, field: keyof Omit<Description, 'lang'>, value: string) =>
        form.setData(
            'descriptions',
            form.data.descriptions.map((description, at) =>
                at === index ? { ...description, [field]: value } : description,
            ),
        );
    return (
        <ContentPanel
            args={args as PanelArgs<unknown>}
            titleAdd={t('admin.page.add_new_title')}
            titleEdit={t('action.edit')}
            stores={props.stores}
            storeId={form.data.store_id}
            storeError={errors.store_id}
            onStore={(value) => form.setData('store_id', value)}
            busy={form.processing}
            onSubmit={submit}
            extraActions={
                record && args.canWrite ? (
                    <DuplicateButton id={record.id} list={args.list} testId="admin-page-form-duplicate" />
                ) : null
            }
        >
            <SeoTabs
                errors={errors}
                testId={args.testId(prefix)}
                seo={
                    <SeoPanel
                        value={form.data.seo}
                        onChange={(next) => form.setData('seo', next)}
                        languages={props.languages}
                        urls={props.seo?.urls}
                        errors={errors}
                        own={(code) => {
                            const text = form.data.descriptions.find((description) => description.lang === code);
                            return { title: text?.name ?? '', description: text?.description ?? '' };
                        }}
                        disabled={!args.canWrite}
                    />
                }
            >
                <LanguageTabs
                    languages={props.languages}
                    hasError={(code) => languageHasError(errors, 'descriptions', code)}
                    testId={id('languages')}
                >
                    {(code) => {
                        const index = form.data.descriptions.findIndex((description) => description.lang === code);
                        const description = form.data.descriptions[index];
                        const key = (field: string) => `descriptions.${code}.${field}`;
                        const field = (name: 'name' | 'keyword' | 'description', label: string, max: number) => (
                            <FormField
                                id={id(`${code}-${name}`)}
                                label={label}
                                error={errors[key(name)]}
                                testId={id(`${code}-${name}`)}
                            >
                                {name === 'description' ? (
                                    <Textarea
                                        id={id(`${code}-${name}`)}
                                        value={description?.[name] ?? ''}
                                        maxLength={max}
                                        rows={3}
                                        disabled={!args.canWrite}
                                        invalid={Boolean(errors[key(name)])}
                                        onChange={(value) => setDescription(index, name, value)}
                                        testId={id(`${code}-${name}`)}
                                    />
                                ) : (
                                    <Input
                                        id={id(`${code}-${name}`)}
                                        value={description?.[name] ?? ''}
                                        maxLength={max}
                                        disabled={!args.canWrite}
                                        invalid={Boolean(errors[key(name)])}
                                        onChange={(value) => setDescription(index, name, value)}
                                        testId={id(`${code}-${name}`)}
                                    />
                                )}
                            </FormField>
                        );
                        return (
                            <>
                                {field('name', t('admin.page.title_field'), props.limits.title)}
                                {field('keyword', t('admin.page.keyword'), props.limits.keyword)}
                                {field('description', t('admin.page.description'), props.limits.description)}
                                <RichEditor
                                    key={code}
                                    id={id(`${code}-content`)}
                                    label={t('admin.page.content')}
                                    value={description?.content ?? ''}
                                    error={errors[key('content')]}
                                    disabled={!args.canWrite}
                                    category="page"
                                    store={imageStore}
                                    awaitingStore={awaitingStore}
                                    onChange={(value) => setDescription(index, 'content', value)}
                                    testId={id(`${code}-content`)}
                                />
                            </>
                        );
                    }}
                </LanguageTabs>
                <MediaPicker
                    id={id('image')}
                    label={t('admin.page.image')}
                    value={form.data.image}
                    category="page"
                    store={imageStore}
                    awaitingStore={awaitingStore}
                    hint={props.imageFolder ? t('admin.front_admin.image_hint', { folder: props.imageFolder }) : null}
                    placeholder={props.imageFolder ? `${props.imageFolder}/` : undefined}
                    error={errors.image}
                    disabled={!args.canWrite}
                    onChange={(value) => form.setData('image', value)}
                    testId={id('image')}
                />
                <FormField
                    id={id('alias')}
                    label={t('admin.page.alias')}
                    hint={t('admin.page.alias_validate')}
                    error={errors.alias}
                    testId={id('alias')}
                >
                    <Input
                        id={id('alias')}
                        value={form.data.alias}
                        maxLength={props.limits.alias}
                        disabled={!args.canWrite}
                        invalid={Boolean(errors.alias)}
                        onChange={(value) => form.setData('alias', value)}
                        testId={id('alias')}
                    />
                </FormField>
                <div className="flex items-center gap-3">
                    <Toggle
                        id={id('status')}
                        checked={form.data.status === '1'}
                        label={t('admin.page.status')}
                        disabled={!args.canWrite}
                        onChange={(on) => form.setData('status', switchValue(on))}
                        testId={id('status')}
                    />
                    <span className="text-sm">{t('admin.page.status')}</span>
                </div>
            </SeoTabs>
        </ContentPanel>
    );
}

type PagePanelArgs = PanelArgs<PageRecord>;

/** Pages page. */
export default function PagesPage(props: PagesProps) {
    const t = useT();
    const canDuplicate = useCan('POST', `${window.location.pathname}/0/duplicate`);
    return (
        <ContentScreen<PageRow, PageRecord>
            {...props}
            titleKey="admin.menu_titles.page_manager"
            testPrefix="front-admin-page"
            rowActions={
                canDuplicate
                    ? (row) => <DuplicateButton id={row.id} list={props.list} testId="admin-page-list-duplicate" />
                    : undefined
            }
            cell={(row, key) => {
                switch (key) {
                    case 'image':
                        return row.image ? (
                            <img src={row.image} alt="" className="size-10 rounded object-cover" />
                        ) : (
                            '—'
                        );
                    case 'title':
                        return row.title ?? '—';
                    case 'status':
                        return (
                            <SwitchBadge
                                on={row.status === 1}
                                label={t(row.status === 1 ? 'admin.active' : 'admin.inactive')}
                            />
                        );
                    default:
                        return String(row[key as keyof PageRow] ?? '');
                }
            }}
            panel={(args) => (
                <PagePanel key={args.record ? JSON.stringify(args.record) : 'new'} args={args} props={props} />
            )}
        />
    );
}
