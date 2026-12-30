/**
 * Newsletter subscribers (`shop::customer/Subscribers`, US-SADM-004): the subscribers of the administrator's stores
 * beside a panel to add or edit one. An address subscribes once per store.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-004
 * @aidlc-story US-SADM-store-content-assignment
 * @aidlc-adr ADR-shop-admin-customer-write-service
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { useT } from '@gp247-core/lib/i18n';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { switchValue, type ListScreenProps } from '../../catalog/listing';

/** A subscriber of the list and of the panel. */
type Subscriber = { id: string; email: string; status: number; storeId: string };

type SubscribersProps = ListScreenProps<Subscriber> & { limits: { email: number } };

/** Subscribers page. */
export default function SubscribersPage(props: SubscribersProps) {
    const t = useT();
    const { limits, stores } = props;
    return (
        <CatalogListScreen<Subscriber>
            {...props}
            // WHY: the list is sorted by creation time (newest first) without showing that column.
            columns={props.columns.filter((column) => column.key !== 'created_at')}
            titleKey="admin.menu_titles.subscribe"
            testPrefix="shop-admin-subscribe"
            cell={(row, key) =>
                key === 'status' ? (
                    <SwitchBadge on={row.status === 1} label={t(row.status === 1 ? 'admin.on' : 'admin.off')} />
                ) : key === 'email' ? (
                    row.email
                ) : (
                    ''
                )
            }
            panel={(args) => (
                <CatalogForm
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    stores={stores}
                    titleAdd={t('admin.subscribe.add_new_title')}
                    titleEdit={t('action.edit')}
                    initial={{
                        email: args.record?.email ?? '',
                        status: switchValue(args.record ? args.record.status === 1 : true),
                    }}
                    fields={[{ name: 'email', label: t('admin.subscribe.email'), max: limits.email }]}
                    switches={[{ name: 'status', label: t('admin.subscribe.status') }]}
                />
            )}
        />
    );
}
