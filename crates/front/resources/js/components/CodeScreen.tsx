/**
 * Screen of a code / name table owned by one store: banner types (US-FADM-001) and link groups (US-FADM-003).
 * The server slugs the code and checks it is free.
 *
 * AI-DLC: unit front-admin · story US-FADM-001
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-001
 * @aidlc-story US-FADM-003
 */

import { FormField, Input } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';
import { ContentPanel, ContentScreen, useContentForm, type PanelArgs } from './ContentScreen';
import { type ListScreenProps } from './listing';

/** A banner type or link group. */
export type CodeRow = { id: string; code: string; name: string };

export type CodeScreenProps = ListScreenProps<CodeRow> & { limits: { code: number; name: number } };

/** Add / edit panel of a code row. */
function CodePanel({
    args,
    labels,
    limits,
    stores,
}: {
    args: PanelArgs<CodeRow>;
    labels: string;
    limits: { code: number; name: number };
    stores: CodeScreenProps['stores'];
}) {
    const t = useT();
    const { form, submit, errors } = useContentForm(
        { code: args.record?.code ?? '', name: args.record?.name ?? '', store_id: '' },
        args as PanelArgs<unknown>,
    );
    const prefix = args.record ? 'edit' : 'add';
    return (
        <ContentPanel
            args={args as PanelArgs<unknown>}
            titleAdd={t(`${labels}.add_new`)}
            titleEdit={t('action.edit')}
            stores={stores}
            storeId={form.data.store_id}
            storeError={errors.store_id}
            onStore={(value) => form.setData('store_id', value)}
            busy={form.processing}
            onSubmit={submit}
        >
            {(['code', 'name'] as const).map((field) => (
                <FormField
                    key={field}
                    id={args.testId(`${prefix}-${field}`)}
                    label={t(`${labels}.${field}`)}
                    error={errors[field]}
                    testId={args.testId(`${prefix}-${field}`)}
                >
                    <Input
                        id={args.testId(`${prefix}-${field}`)}
                        value={form.data[field]}
                        maxLength={limits[field]}
                        disabled={!args.canWrite}
                        invalid={Boolean(errors[field])}
                        onChange={(value) => form.setData(field, value)}
                        testId={args.testId(`${prefix}-${field}`)}
                    />
                </FormField>
            ))}
        </ContentPanel>
    );
}

/** The list of `labels` (`admin.banner_type`, `admin.link_group`) beside its panel. */
export function CodeScreen({ labels, testPrefix, ...props }: CodeScreenProps & { labels: string; testPrefix: string }) {
    return (
        <ContentScreen<CodeRow, CodeRow>
            {...props}
            titleKey={`${labels}.title`}
            testPrefix={testPrefix}
            cell={(row, key) => (key === 'code' ? <code>{row.code}</code> : row.name)}
            panel={(args) => (
                <CodePanel
                    key={args.record ? JSON.stringify(args.record) : 'new'}
                    args={args}
                    labels={labels}
                    limits={props.limits}
                    stores={props.stores}
                />
            )}
        />
    );
}
