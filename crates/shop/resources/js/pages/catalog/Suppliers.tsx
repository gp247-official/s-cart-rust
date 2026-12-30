/**
 * Suppliers (`shop::catalog/Suppliers`, US-SADM-002): the list of suppliers beside a panel to add a supplier or edit
 * the open one.
 *
 * AI-DLC: unit shop-admin · story US-SADM-002
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-002
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { MediaPicker } from '@gp247-core/components/MediaPicker';
import { useT } from '@gp247-core/lib/i18n';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { type ListScreenProps } from '../../catalog/listing';

/** A supplier of the list and of the panel. */
type Supplier = {
    id: string;
    storeId: string;
    name: string;
    alias: string;
    image: string | null;
    url: string | null;
    email: string | null;
    phone: string | null;
    address: string | null;
    sort: number;
};

type SuppliersProps = ListScreenProps<Supplier> & {
    limits: { name: number; alias: number; url: number; image: number; email: number; phone: number; address: number };
};

/** Suppliers page. */
export default function SuppliersPage(props: SuppliersProps) {
    const t = useT();
    const { limits, stores } = props;
    return (
        <CatalogListScreen<Supplier>
            {...props}
            titleKey="admin.menu_titles.supplier"
            testPrefix="shop-admin-supplier"
            cell={(row, key) => String(row[key as keyof Supplier] ?? '')}
            panel={(args) => (
                <CatalogForm
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    stores={stores}
                    titleAdd={t('admin.supplier.add_new_title')}
                    titleEdit={t('action.edit')}
                    initial={{
                        name: args.record?.name ?? '',
                        alias: args.record?.alias ?? '',
                        image: args.record?.image ?? '',
                        url: args.record?.url ?? '',
                        email: args.record?.email ?? '',
                        phone: args.record?.phone ?? '',
                        address: args.record?.address ?? '',
                        sort: String(args.record?.sort ?? 0),
                    }}
                    fields={[
                        { name: 'name', label: t('admin.supplier.name'), max: limits.name },
                        {
                            name: 'alias',
                            label: t('admin.catalog.alias'),
                            max: limits.alias,
                            hint: t('admin.supplier.alias_validate'),
                        },
                        { name: 'email', label: t('admin.supplier.email'), max: limits.email },
                        { name: 'phone', label: t('admin.supplier.phone'), max: limits.phone },
                        { name: 'address', label: t('admin.supplier.address'), max: limits.address },
                        { name: 'url', label: t('admin.supplier.url'), max: limits.url },
                        { name: 'sort', label: t('admin.supplier.sort'), numeric: true },
                    ]}
                    extra={(form) => (
                        <MediaPicker
                            category="supplier"
                            store={args.record?.storeId ?? form.data.store_id}
                            awaitingStore={!args.record && Boolean(stores) && !form.data.store_id}
                            hint={t('admin.catalog.image_hint')}
                            id={args.testId(`${args.record ? 'edit' : 'add'}-image-input`)}
                            label={t('admin.supplier.image')}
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
