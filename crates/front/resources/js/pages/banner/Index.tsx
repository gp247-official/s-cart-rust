/**
 * Banners (`front::banner/Index`, US-FADM-001): the list of banners beside a panel to add a banner or edit the
 * open one. Banner types and the image folder offered are those of the banner's store.
 *
 * AI-DLC: unit front-admin · story US-FADM-001
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-001
 * @aidlc-story US-FADM-store-content-assignment
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { Link } from '@inertiajs/react';
import { FormField, Input, Select, Toggle, type SelectOption } from '@gp247-core/components/fields';
import { MediaPicker } from '@gp247-core/components/MediaPicker';
import { RichEditor } from '@gp247-core/components/RichEditor';
import { useT } from '@gp247-core/lib/i18n';
import { storeOfFolder } from '@gp247-core/lib/media';
import { ContentPanel, ContentScreen, useContentForm, type PanelArgs } from '../../components/ContentScreen';
import { switchValue, withNone, type ListScreenProps } from '../../components/listing';

/** A banner of the list and of the panel. */
type Banner = {
    id: string;
    name: string | null;
    image: string | null;
    url: string | null;
    target: string | null;
    html: string | null;
    status: number;
    sort: number;
    type: string;
};

type BannersProps = ListScreenProps<Banner> & {
    types: { value: string; name: string }[];
    targets: string[];
    imageFolder: string | null;
    limits: { name: number; url: number };
};

/** Add / edit panel of a banner. */
function BannerPanel({ args, props }: { args: PanelArgs<Banner>; props: BannersProps }) {
    const t = useT();
    const record = args.record;
    const { form, submit, errors } = useContentForm(
        {
            name: record?.name ?? '',
            image: record?.image ?? '',
            url: record?.url ?? '',
            type: record?.type ?? '',
            target: record?.target ?? '_self',
            sort: String(record?.sort ?? 0),
            html: record?.html ?? '',
            status: switchValue(record ? record.status === 1 : true),
            store_id: '',
        },
        args as PanelArgs<unknown>,
    );
    const prefix = record ? 'edit' : 'add';
    const id = (field: string) => args.testId(`${prefix}-${field}`);
    const imageStore = storeOfFolder(props.imageFolder) || form.data.store_id;
    const awaitingStore = !record && Boolean(props.stores) && !form.data.store_id;
    const types: SelectOption[] = withNone(
        t('admin.front_admin.none'),
        props.types.map((type) => ({ value: type.value, label: type.name })),
    );
    const targets: SelectOption[] = props.targets.map((target) => ({ value: target, label: target }));
    const text = (field: 'name' | 'url' | 'sort', label: string, max?: number) => (
        <FormField id={id(field)} label={label} error={errors[field]} testId={id(field)}>
            <Input
                id={id(field)}
                value={form.data[field]}
                maxLength={max}
                inputMode={field === 'sort' ? 'numeric' : undefined}
                disabled={!args.canWrite}
                invalid={Boolean(errors[field])}
                onChange={(value) => form.setData(field, value)}
                testId={id(field)}
            />
        </FormField>
    );
    return (
        <ContentPanel
            args={args as PanelArgs<unknown>}
            titleAdd={t('admin.banner.add_new')}
            titleEdit={t('action.edit')}
            stores={props.stores}
            storeId={form.data.store_id}
            storeError={errors.store_id}
            onStore={(value) => form.setData('store_id', value)}
            busy={form.processing}
            onSubmit={submit}
        >
            {text('name', t('admin.banner.title'), props.limits.name)}
            <MediaPicker
                id={id('image')}
                label={t('admin.banner.image')}
                value={form.data.image}
                category="banner"
                store={imageStore}
                awaitingStore={awaitingStore}
                hint={props.imageFolder ? t('admin.front_admin.image_hint', { folder: props.imageFolder }) : null}
                placeholder={props.imageFolder ? `${props.imageFolder}/` : undefined}
                error={errors.image}
                disabled={!args.canWrite}
                onChange={(value) => form.setData('image', value)}
                testId={id('image')}
            />
            {text('url', t('admin.banner.url'), props.limits.url)}
            <FormField id={id('type')} label={t('admin.banner.type')} error={errors.type} testId={id('type')}>
                <Select
                    id={id('type')}
                    value={form.data.type}
                    options={types}
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.type)}
                    onChange={(value) => form.setData('type', value)}
                    testId={id('type')}
                />
            </FormField>
            <FormField id={id('target')} label={t('admin.banner.target')} error={errors.target} testId={id('target')}>
                <Select
                    id={id('target')}
                    value={form.data.target}
                    options={targets}
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.target)}
                    onChange={(value) => form.setData('target', value)}
                    testId={id('target')}
                />
            </FormField>
            {text('sort', t('admin.banner.sort'))}
            <RichEditor
                id={id('html')}
                label={t('admin.banner.html')}
                value={form.data.html}
                error={errors.html}
                disabled={!args.canWrite}
                category="banner"
                store={imageStore}
                awaitingStore={awaitingStore}
                onChange={(value) => form.setData('html', value)}
                testId={id('html')}
            />
            <div className="flex items-center gap-3">
                <Toggle
                    id={id('status')}
                    checked={form.data.status === '1'}
                    label={t('admin.banner.status')}
                    disabled={!args.canWrite}
                    onChange={(on) => form.setData('status', switchValue(on))}
                    testId={id('status')}
                />
                <span className="text-sm">{t('admin.banner.status')}</span>
            </div>
        </ContentPanel>
    );
}

/** Banners page. */
export default function BannersPage(props: BannersProps) {
    const t = useT();
    return (
        <ContentScreen<Banner, Banner>
            {...props}
            titleKey="admin.menu_titles.banner"
            testPrefix="front-admin-banner"
            actions={
                <Link
                    href="banner_type"
                    className="inline-flex min-h-6 items-center text-sm text-brand-700 hover:underline dark:text-brand-300"
                    data-testid="front-admin-banner-types-link"
                >
                    {t('admin.banner_type.title')}
                </Link>
            }
            cell={(row, key) => {
                switch (key) {
                    case 'image':
                        return row.image ? (
                            <img
                                src={row.image}
                                alt={row.name || row.image}
                                className="h-12 w-20 rounded object-cover"
                            />
                        ) : (
                            '—'
                        );
                    case 'status':
                        return (
                            <SwitchBadge
                                on={row.status === 1}
                                label={t(row.status === 1 ? 'admin.active' : 'admin.inactive')}
                            />
                        );
                    default:
                        return String(row[key as keyof Banner] ?? '');
                }
            }}
            panel={(args) => (
                <BannerPanel key={args.record ? JSON.stringify(args.record) : 'new'} args={args} props={props} />
            )}
        />
    );
}
