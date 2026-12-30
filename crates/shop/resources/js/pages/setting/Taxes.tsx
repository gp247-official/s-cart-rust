/**
 * Taxes (`shop::setting/Taxes`, US-SADM-005): the taxes of the administrator's stores beside a panel to add or edit
 * one. The rate accepts up to four decimals (8.375 %).
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-005
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-adr ADR-shop-admin-customers-config-php-deviations
 */

import { useT } from '@gp247-core/lib/i18n';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { type ListScreenProps } from '../../catalog/listing';

/** A tax of the list and of the panel. */
type Tax = { id: number; name: string; value: string; storeId: string };

type TaxesProps = ListScreenProps<Tax> & { limits: { name: number; value: string } };

/** Taxes page. */
export default function TaxesPage(props: TaxesProps) {
    const t = useT();
    const { limits, stores } = props;
    return (
        <CatalogListScreen<Tax>
            {...props}
            // WHY: the list is sorted by creation time (newest first) without showing that column.
            columns={props.columns.filter((column) => column.key !== 'created_at')}
            titleKey="admin.menu_titles.tax"
            testPrefix="shop-admin-tax"
            cell={(row, key) => (key === 'value' ? `${row.value} %` : String(row[key as keyof Tax] ?? ''))}
            panel={(args) => (
                <CatalogForm
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    stores={stores}
                    titleAdd={t('admin.tax.add_new_title')}
                    titleEdit={t('action.edit')}
                    initial={{ name: args.record?.name ?? '', value: args.record?.value ?? '' }}
                    fields={[
                        { name: 'name', label: t('admin.tax.name'), max: limits.name },
                        {
                            name: 'value',
                            label: t('admin.tax.value'),
                            numeric: true,
                            hint: `0 – ${limits.value} %`,
                        },
                    ]}
                />
            )}
        />
    );
}
