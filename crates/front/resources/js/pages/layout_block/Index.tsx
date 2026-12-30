/**
 * Layout blocks (`front::layout_block/Index`, US-FADM-004): blocks of the store's layout beside a panel to add one
 * or edit the open one. Every picker offers only what the storefront renders for the block's store; a block of
 * another template than the one the store uses now is flagged in the list.
 *
 * AI-DLC: unit front-admin · story US-FADM-004
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-004
 * @aidlc-story US-FADM-store-content-assignment
 * @aidlc-adr ADR-front-admin-layout-block-pickers
 */

import { SwitchBadge } from '@gp247-core/components/Card';
import { FormField, Input, Select, Toggle, type SelectOption } from '@gp247-core/components/fields';
import { OwnPasswordField } from '@gp247-core/components/OwnPasswordField';
import { RichEditor } from '@gp247-core/components/RichEditor';
import { useT } from '@gp247-core/lib/i18n';
import { ContentPanel, ContentScreen, useContentForm, type PanelArgs } from '../../components/ContentScreen';
import { switchValue, withNone, type ListScreenProps } from '../../components/listing';
import { TokenMultiSelect } from '../../components/TokenMultiSelect';

/** A block of the list and of the panel. */
type Block = {
    id: string;
    name: string;
    position: string;
    page: string | null;
    type: string;
    text: string | null;
    status: number;
    sort: number;
    template: string;
};

type BlocksProps = ListScreenProps<Block> & {
    positions: SelectOption[];
    pages: SelectOption[];
    kinds: string[];
    rawHtml: boolean;
    views: string[];
    aliases: string[];
    template: string | null;
    currentTemplate: string | null;
    limits: { name: number };
};

/** Tokens of a stored page list. */
function tokens(page: string | null): string[] {
    if (!page) return [];
    return page.trim() === '*'
        ? ['*']
        : page
              .split(',')
              .map((token) => token.trim())
              .filter(Boolean);
}

/** Whether saving `data` over `record` writes raw HTML, which the server takes only with the password. */
export function writesRawHtml(
    record: Pick<Block, 'type' | 'text'> | null,
    data: { type: string; text: string },
): boolean {
    return data.type === 'html' && !(record?.type === 'html' && (record.text ?? '') === data.text);
}

/** Add / edit panel of a block. */
function BlockPanel({ args, props }: { args: PanelArgs<Block>; props: BlocksProps }) {
    const t = useT();
    const record = args.record;
    const { form, submit, errors } = useContentForm(
        {
            name: record?.name ?? '',
            position: record?.position ?? '',
            page: tokens(record?.page ?? '*'),
            type: record?.type ?? props.kinds[0],
            text: record?.text ?? '',
            sort: String(record?.sort ?? 0),
            status: switchValue(record ? record.status === 1 : true),
            store_id: '',
            current_password: '',
        },
        args as PanelArgs<unknown>,
        (data) => (props.rawHtml && writesRawHtml(record, data) ? `${args.url}/html` : args.url),
    );
    const asksPassword = args.canWrite && props.rawHtml && writesRawHtml(record, form.data);
    const prefix = record ? 'edit' : 'add';
    const id = (field: string) => args.testId(`${prefix}-${field}`);
    const none = t('admin.front_admin.none');
    const textField = () => {
        if (form.data.type === 'html') {
            return (
                <RichEditor
                    id={id('text')}
                    label={t('admin.layout_block.text')}
                    hint={t('admin.layout_block.text_help')}
                    value={form.data.text}
                    error={errors.text}
                    disabled={!args.canWrite || !props.rawHtml}
                    category="content"
                    store={form.data.store_id}
                    awaitingStore={!record && Boolean(props.stores) && !form.data.store_id}
                    onChange={(value) => form.setData('text', value)}
                    testId={id('text')}
                />
            );
        }
        const choices = form.data.type === 'view' ? props.views : props.aliases;
        return (
            <FormField
                id={id('text')}
                label={t('admin.layout_block.text')}
                hint={form.data.type === 'view' && choices.length === 0 ? t('admin.layout_block.view_empty') : null}
                error={errors.text}
                testId={id('text')}
            >
                <Select
                    id={id('text')}
                    value={form.data.text}
                    options={withNone(
                        none,
                        choices.map((choice) => ({ value: choice, label: choice })),
                    )}
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.text)}
                    onChange={(value) => form.setData('text', value)}
                    testId={id('text')}
                />
            </FormField>
        );
    };
    return (
        <ContentPanel
            args={args as PanelArgs<unknown>}
            titleAdd={t('admin.layout_block.add_new_title')}
            titleEdit={t('action.edit')}
            stores={props.stores}
            storeId={form.data.store_id}
            storeError={errors.store_id}
            onStore={(value) => form.setData('store_id', value)}
            busy={form.processing}
            onSubmit={submit}
        >
            <FormField id={id('name')} label={t('admin.layout_block.name')} error={errors.name} testId={id('name')}>
                <Input
                    id={id('name')}
                    value={form.data.name}
                    maxLength={props.limits.name}
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.name)}
                    onChange={(value) => form.setData('name', value)}
                    testId={id('name')}
                />
            </FormField>
            <FormField id={id('type')} label={t('admin.layout_block.type')} error={errors.type} testId={id('type')}>
                <Select
                    id={id('type')}
                    value={form.data.type}
                    options={props.kinds.map((kind) => ({ value: kind, label: kind }))}
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.type)}
                    onChange={(value) => {
                        form.setData('type', value);
                        form.setData('text', '');
                    }}
                    testId={id('type')}
                />
            </FormField>
            <FormField
                id={id('position')}
                label={t('admin.layout_block.position')}
                error={errors.position}
                testId={id('position')}
            >
                <Select
                    id={id('position')}
                    value={form.data.position}
                    options={withNone(none, props.positions)}
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.position)}
                    onChange={(value) => form.setData('position', value)}
                    testId={id('position')}
                />
            </FormField>
            <TokenMultiSelect
                id={id('page')}
                label={t('admin.layout_block.page')}
                // WHY: the server writes `front_home — Home page`; the code says nothing to a shop owner.
                options={props.pages.map((page) => ({
                    ...page,
                    label: page.label.replace(`${page.value} — `, ''),
                }))}
                value={form.data.page}
                error={errors.page}
                disabled={!args.canWrite}
                onChange={(value) => form.setData('page', value)}
                testId={id('page')}
            />
            {textField()}
            <FormField id={id('sort')} label={t('admin.layout_block.sort')} error={errors.sort} testId={id('sort')}>
                <Input
                    id={id('sort')}
                    value={form.data.sort}
                    inputMode="numeric"
                    disabled={!args.canWrite}
                    invalid={Boolean(errors.sort)}
                    onChange={(value) => form.setData('sort', value)}
                    testId={id('sort')}
                />
            </FormField>
            <div className="flex items-center gap-3">
                <Toggle
                    id={id('status')}
                    checked={form.data.status === '1'}
                    label={t('admin.layout_block.status')}
                    disabled={!args.canWrite}
                    onChange={(on) => form.setData('status', switchValue(on))}
                    testId={id('status')}
                />
                <span className="text-sm">{t('admin.layout_block.status')}</span>
            </div>
            {asksPassword ? (
                <OwnPasswordField
                    id={id('block')}
                    value={form.data.current_password}
                    hint={t('admin.front_admin.layout_block.password_hint')}
                    error={errors.current_password}
                    testId={id('own-password')}
                    onChange={(value) => form.setData('current_password', value)}
                />
            ) : null}
        </ContentPanel>
    );
}

/** Layout blocks page. */
export default function LayoutBlocksPage(props: BlocksProps) {
    const t = useT();
    return (
        <ContentScreen<Block, Block>
            {...props}
            titleKey="admin.menu_titles.layout_block"
            testPrefix="front-admin-layout-block"
            cell={(row, key) => {
                switch (key) {
                    case 'template':
                        return row.template === props.currentTemplate ? (
                            row.template
                        ) : (
                            <span
                                className="text-amber-700 dark:text-amber-300"
                                data-testid="front-admin-layout-block-other-template"
                            >
                                {row.template} — {t('admin.front_admin.layout_block.other_template')}
                            </span>
                        );
                    case 'status':
                        return (
                            <SwitchBadge
                                on={row.status === 1}
                                label={t(row.status === 1 ? 'admin.active' : 'admin.inactive')}
                            />
                        );
                    default:
                        return String(row[key as keyof Block] ?? '');
                }
            }}
            panel={(args) => (
                <BlockPanel key={args.record ? JSON.stringify(args.record) : 'new'} args={args} props={props} />
            )}
        />
    );
}
