/**
 * Links (`front::link/Index`, US-FADM-003): menu links and collections beside a panel to add one or edit the open
 * one. Link groups and collections offered are those of the link's store; a collection needs no address.
 *
 * AI-DLC: unit front-admin · story US-FADM-003
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-003
 * @aidlc-story US-FADM-store-content-assignment
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { Link } from '@inertiajs/react';
import { FormField, Input, Select, Toggle, type SelectOption } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';
import { ContentPanel, ContentScreen, useContentForm, type PanelArgs } from '../../components/ContentScreen';
import { switchValue, withNone, type ListScreenProps } from '../../components/listing';

/** A link of the list and of the panel. */
type LinkRow = {
    id: string;
    name: string;
    url: string | null;
    target: string;
    group: string;
    type: string | null;
    collectionId: string | null;
    collectionName: string | null;
    status: number;
    sort: number;
};

type LinksProps = ListScreenProps<LinkRow> & {
    groups: { value: string; name: string }[];
    collections: SelectOption[];
    targets: string[];
    limits: { name: number; url: number };
};

/** Add / edit panel of a link. */
function LinkPanel({ args, props }: { args: PanelArgs<LinkRow>; props: LinksProps }) {
    const t = useT();
    const record = args.record;
    const { form, submit, errors } = useContentForm(
        {
            name: record?.name ?? '',
            type: record?.type ?? '',
            url: record?.type === 'collection' ? '' : (record?.url ?? ''),
            target: record?.target ?? '_self',
            collection_id: record?.collectionId ?? '',
            group: record?.group ?? '',
            sort: String(record?.sort ?? 0),
            status: switchValue(record ? record.status === 1 : true),
            store_id: '',
        },
        args as PanelArgs<unknown>,
    );
    const prefix = record ? 'edit' : 'add';
    const id = (field: string) => args.testId(`${prefix}-${field}`);
    const collection = form.data.type === 'collection';
    const none = t('admin.front_admin.none');
    const select = (field: 'type' | 'target' | 'collection_id' | 'group', label: string, options: SelectOption[]) => (
        <FormField id={id(field)} label={label} error={errors[field]} testId={id(field)}>
            <Select
                id={id(field)}
                value={form.data[field]}
                options={options}
                disabled={!args.canWrite}
                invalid={Boolean(errors[field])}
                onChange={(value) => form.setData(field, value)}
                testId={id(field)}
            />
        </FormField>
    );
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
            titleAdd={t('admin.link.add_new_title')}
            titleEdit={t('action.edit')}
            stores={props.stores}
            storeId={form.data.store_id}
            storeError={errors.store_id}
            onStore={(value) => form.setData('store_id', value)}
            busy={form.processing}
            onSubmit={submit}
        >
            {text('name', t('admin.link.name'), props.limits.name)}
            {select('type', t('admin.link.type'), [
                { value: '', label: t('admin.link.type_single') },
                { value: 'collection', label: t('admin.link.type_collection') },
            ])}
            {collection ? null : text('url', t('admin.link.url'), props.limits.url)}
            {collection
                ? null
                : select(
                      'target',
                      t('admin.link.target'),
                      props.targets.map((target) => ({ value: target, label: target })),
                  )}
            {collection ? null : select('collection_id', t('admin.link.collection'), withNone(none, props.collections))}
            {select(
                'group',
                t('admin.link.group'),
                withNone(
                    none,
                    props.groups.map((group) => ({ value: group.value, label: `${group.name} (${group.value})` })),
                ),
            )}
            {text('sort', t('admin.link.sort'))}
            <div className="flex items-center gap-3">
                <Toggle
                    id={id('status')}
                    checked={form.data.status === '1'}
                    label={t('admin.link.status')}
                    disabled={!args.canWrite}
                    onChange={(on) => form.setData('status', switchValue(on))}
                    testId={id('status')}
                />
                <span className="text-sm">{t('admin.link.status')}</span>
            </div>
        </ContentPanel>
    );
}

/** Links page. */
export default function LinksPage(props: LinksProps) {
    const t = useT();
    return (
        <ContentScreen<LinkRow, LinkRow>
            {...props}
            titleKey="admin.menu_titles.link_block"
            testPrefix="front-admin-link"
            actions={
                <Link
                    href="link_group"
                    className="inline-flex min-h-6 items-center text-sm text-brand-700 hover:underline dark:text-brand-300"
                    data-testid="front-admin-link-groups-link"
                >
                    {t('admin.link_group.title')}
                </Link>
            }
            cell={(row, key) => {
                switch (key) {
                    case 'name':
                        return row.type === 'collection' ? `▸ ${row.name}` : row.name;
                    case 'collection':
                        return row.collectionName ?? '—';
                    case 'status':
                        return (
                            <SwitchBadge
                                on={row.status === 1}
                                label={t(row.status === 1 ? 'admin.active' : 'admin.inactive')}
                            />
                        );
                    default:
                        return String(row[key as keyof LinkRow] ?? '');
                }
            }}
            panel={(args) => (
                <LinkPanel key={args.record ? JSON.stringify(args.record) : 'new'} args={args} props={props} />
            )}
        />
    );
}
