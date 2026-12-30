/**
 * Brands (`shop::catalog/Brands`, US-SADM-002): the list of brands beside a panel to add a brand or edit the open
 * one. The server checks every field and the store of the record.
 *
 * AI-DLC: unit shop-admin · story US-SADM-002
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-002
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { MediaPicker } from '@gp247-core/components/MediaPicker';
import { useT } from '@gp247-core/lib/i18n';
import { type SeoPanelState } from '@gp247-front/components/seoPreview';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { switchValue, type ListScreenProps } from '../../catalog/listing';

/** A brand of the list and of the panel. */
type Brand = {
    id: string;
    storeId: string;
    name: string;
    alias: string;
    image: string | null;
    url: string | null;
    sort: number;
    status: number;
};

type BrandsProps = ListScreenProps<Brand> & {
    languages: { code: string; name: string }[];
    /** SEO panel state of the open brand (blank for a new one). */
    seo: SeoPanelState | null;
    limits: { name: number; alias: number; url: number; image: number };
};

/** Brands page. */
export default function BrandsPage(props: BrandsProps) {
    const t = useT();
    const { limits, stores, languages, seo } = props;
    return (
        <CatalogListScreen<Brand>
            {...props}
            titleKey="admin.menu_titles.brand"
            testPrefix="shop-admin-brand"
            cell={(row, key) =>
                key === 'status' ? (
                    <SwitchBadge on={row.status === 1} label={t(row.status === 1 ? 'admin.on' : 'admin.off')} />
                ) : (
                    String(row[key as keyof Brand] ?? '')
                )
            }
            panel={(args) => (
                <CatalogForm
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    stores={stores}
                    titleAdd={t('admin.brand.add_new_title')}
                    titleEdit={t('action.edit')}
                    initial={{
                        name: args.record?.name ?? '',
                        alias: args.record?.alias ?? '',
                        image: args.record?.image ?? '',
                        url: args.record?.url ?? '',
                        sort: String(args.record?.sort ?? 0),
                        status: switchValue(args.record ? args.record.status === 1 : true),
                    }}
                    fields={[
                        { name: 'name', label: t('admin.brand.name'), max: limits.name },
                        {
                            name: 'alias',
                            label: t('admin.brand.alias'),
                            max: limits.alias,
                            hint: t('admin.brand.alias_validate'),
                        },
                        { name: 'url', label: t('admin.brand.url'), max: limits.url },
                        { name: 'sort', label: t('admin.brand.sort'), numeric: true },
                    ]}
                    switches={[{ name: 'status', label: t('admin.brand.status') }]}
                    seo={{ state: seo, languages, nameField: 'name' }}
                    extra={(form) => (
                        <MediaPicker
                            category="brand"
                            store={args.record?.storeId ?? form.data.store_id}
                            awaitingStore={!args.record && Boolean(stores) && !form.data.store_id}
                            hint={t('admin.catalog.image_hint')}
                            id={args.testId(`${args.record ? 'edit' : 'add'}-image-input`)}
                            label={t('admin.brand.image')}
                            value={form.data.image ?? ''}
                            error={form.errors.image}
                            maxLength={limits.image}
                            disabled={!args.canWrite}
                            onChange={(value) => form.setData('image', value)}
                            testId={args.testId(`${args.record ? 'edit' : 'add'}-image`)}
                        />
                    )}
                />
            )}
        />
    );
}
