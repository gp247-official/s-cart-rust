/**
 * Attribute groups (`shop::catalog/AttributeGroups`, US-SADM-002): the variant groups beside a panel to add one or
 * edit the open one; each group shows as radio buttons or a select on the product page.
 *
 * AI-DLC: unit shop-admin · story US-SADM-002
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-002
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { FormField, Select } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { type ListScreenProps } from '../../catalog/listing';

/** An attribute group of the list and of the panel. */
type AttributeGroup = { id: string; name: string; type: string };

type AttributeGroupsProps = ListScreenProps<AttributeGroup> & {
    types: string[];
    limits: { name: number };
};

/** Attribute groups page. */
export default function AttributeGroupsPage(props: AttributeGroupsProps) {
    const t = useT();
    const { limits, stores, types } = props;
    return (
        <CatalogListScreen<AttributeGroup>
            {...props}
            titleKey="admin.menu_titles.attribute_group"
            testPrefix="shop-admin-attribute-group"
            cell={(row, key) => String(row[key as keyof AttributeGroup] ?? '')}
            panel={(args) => (
                <CatalogForm
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    stores={stores}
                    titleAdd={t('admin.product_attribute_group.add_new')}
                    titleEdit={t('action.edit')}
                    initial={{ name: args.record?.name ?? '', type: args.record?.type ?? types[0] ?? 'radio' }}
                    fields={[{ name: 'name', label: t('admin.product_attribute_group.name'), max: limits.name }]}
                    extra={(form) => {
                        const id = args.testId(`${args.record ? 'edit' : 'add'}-type`);
                        return (
                            <FormField
                                id={id}
                                label={t('admin.product_attribute_group.type')}
                                error={form.errors.type}
                                testId={id}
                            >
                                <Select
                                    id={id}
                                    value={form.data.type ?? ''}
                                    options={types.map((type) => ({ value: type, label: type }))}
                                    disabled={!args.canWrite}
                                    invalid={Boolean(form.errors.type)}
                                    onChange={(value) => form.setData('type', value)}
                                    testId={id}
                                />
                            </FormField>
                        );
                    }}
                />
            )}
        />
    );
}
