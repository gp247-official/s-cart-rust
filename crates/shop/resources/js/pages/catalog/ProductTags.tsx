/**
 * Product tags (`shop::catalog/ProductTags`, US-SADM-product-tag-manager): the site-wide tags with the number of
 * products carrying each. Only an administrator of the main store changes them; the server enforces it.
 *
 * AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-product-tag-manager
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { useT } from '@gp247-core/lib/i18n';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { switchValue, type ListScreenProps } from '../../catalog/listing';

/** A tag of the list and of the panel. */
type Tag = { id: string; name: string; alias: string; sort: number; status: number; products: number };

type ProductTagsProps = ListScreenProps<Tag> & {
    rootOnly: boolean;
    limits: { name: number; alias: number };
};

/** Product tags page. */
export default function ProductTagsPage(props: ProductTagsProps) {
    const t = useT();
    const { limits, rootOnly } = props;
    return (
        <CatalogListScreen<Tag>
            {...props}
            stores={null}
            titleKey="admin.menu_titles.product_tag"
            // WHY: same `data-testid` prefix as the S-Cart PHP screen (`shop-admin-product-tag-*`), so E2E journeys carry over.
            testPrefix="shop-admin-product-tag"
            canWrite={!rootOnly}
            notice={rootOnly ? t('admin.catalog.rule.root_only') : null}
            cell={(row, key) =>
                key === 'status' ? (
                    <SwitchBadge on={row.status === 1} label={t(row.status === 1 ? 'admin.on' : 'admin.off')} />
                ) : (
                    String(row[key as keyof Tag] ?? '')
                )
            }
            panel={(args) => (
                <CatalogForm
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    titleAdd={t('admin.product_tag.add_new')}
                    titleEdit={t('action.edit')}
                    initial={{
                        name: args.record?.name ?? '',
                        alias: args.record?.alias ?? '',
                        sort: String(args.record?.sort ?? 0),
                        status: switchValue(args.record ? args.record.status === 1 : true),
                    }}
                    fields={[
                        { name: 'name', label: t('admin.product_tag.name'), max: limits.name },
                        { name: 'alias', label: t('admin.product_tag.alias'), max: limits.alias },
                        { name: 'sort', label: t('product.sort'), numeric: true },
                    ]}
                    switches={[{ name: 'status', label: t('product.status') }]}
                />
            )}
        />
    );
}
