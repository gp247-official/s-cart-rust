/**
 * Currencies (`shop::setting/Currencies`, US-SADM-005): the currencies beside a panel to add or edit one. The base
 * currency carries a badge and cannot be deleted, and only its look can be edited; "Change base" opens a dialog that converts every price
 * after an explicit confirmation. Only the root store writes currencies.
 *
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-005
 * @aidlc-story US-CMP-base-currency-explicit
 * @aidlc-story US-SADM-currency-delete-guard
 * @aidlc-story US-SADM-currency-rebase-ui
 * @aidlc-adr ADR-shop-admin-currency-base-invariant
 */

import { useForm, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, SwitchBadge } from '@gp247-core/components/Card';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';
import { CatalogForm, CatalogListScreen } from '../../catalog/CatalogListScreen';
import { switchValue, type ListScreenProps } from '../../catalog/listing';
import { canSubmitRebase, suggestedRate, type RebaseTarget } from '../../setting/rebase';

/** A currency of the list and of the panel. */
type Currency = {
    id: number;
    name: string;
    code: string;
    symbol: string;
    exchangeRate: string;
    precision: number;
    symbolFirst: number;
    thousands: string;
    status: number;
    isBase: number;
    sort: number;
};

type CurrenciesProps = ListScreenProps<Currency> & {
    rootStore: boolean;
    baseCode: string | null;
    targets: RebaseTarget[];
    limits: { name: number; code: number; symbol: number; thousands: number; precision: number };
};

const testId = (element: string) => `shop-admin-currency-${element}`;

/** Currencies page. */
export default function CurrenciesPage(props: CurrenciesProps) {
    const t = useT();
    const { limits, rootStore, baseCode, targets } = props;
    const [rebasing, setRebasing] = useState(false);
    // WHY: read from the page, because a refused form is rebuilt from the figures the refusal came with and loses its own
    // errors.
    const errors = usePage().props.errors as Partial<Record<string, string>> | undefined;
    const baseChanged = errors?.opened_base;
    return (
        <>
            <CatalogListScreen<Currency>
                {...props}
                titleKey="admin.menu_titles.currency"
                testPrefix="shop-admin-currency"
                canWrite={rootStore}
                notice={rootStore ? null : t('admin.catalog.rule.root_only')}
                cell={(row, key) => {
                    if (key === 'code') {
                        return (
                            <span>
                                {row.code}
                                {row.isBase === 1 ? (
                                    <span
                                        className="ml-2 rounded bg-brand-100 px-2 py-0.5 text-xs font-medium text-brand-800 dark:bg-brand-900 dark:text-brand-100"
                                        data-testid={testId('base-badge')}
                                    >
                                        {t('admin.currency.base_label')}
                                    </span>
                                ) : null}
                            </span>
                        );
                    }
                    if (key === 'name') {
                        return `${row.name} (${row.symbol})`;
                    }
                    if (key === 'status') {
                        return (
                            <SwitchBadge on={row.status === 1} label={t(row.status === 1 ? 'admin.on' : 'admin.off')} />
                        );
                    }
                    if (key === 'exchange_rate') {
                        return row.exchangeRate;
                    }
                    return String(row[key as keyof Currency] ?? '');
                }}
                panel={(args) => (
                    <>
                        {rootStore && targets.length > 0 ? (
                            <Card title={t('admin.currency.rebase_title')} testId={testId('rebase-card')}>
                                <p className="text-sm">
                                    {t('admin.currency.rebase_current_base')}:{' '}
                                    <strong data-testid={testId('rebase-current')}>
                                        {baseCode ?? t('admin.currency.base_none')}
                                    </strong>
                                </p>
                                <div className="mt-3">
                                    <Button
                                        variant="secondary"
                                        onClick={() => setRebasing(true)}
                                        testId={testId('rebase-button')}
                                    >
                                        {t('admin.currency.rebase_button')}
                                    </Button>
                                </div>
                            </Card>
                        ) : null}
                        <CatalogForm
                            key={`${baseCode ?? ''}:${args.record ? JSON.stringify(args.record) : 'new'}`}
                            args={args}
                            titleAdd={t('admin.currency.add_new_title')}
                            titleEdit={t('action.edit')}
                            initial={{
                                name: args.record?.name ?? '',
                                code: args.record?.code ?? '',
                                symbol: args.record?.symbol ?? '',
                                exchange_rate: args.record?.exchangeRate ?? '1',
                                precision: String(args.record?.precision ?? 2),
                                thousands: args.record?.thousands ?? ',',
                                sort: String(args.record?.sort ?? 0),
                                symbol_first: switchValue(args.record ? args.record.symbolFirst === 1 : false),
                                status: switchValue(args.record ? args.record.status === 1 : true),
                                opened_base: baseCode ?? '',
                            }}
                            notice={
                                <>
                                    {baseChanged ? (
                                        <p
                                            className="rounded border border-amber-300 bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
                                            role="alert"
                                            data-testid={testId('base-changed')}
                                        >
                                            {baseChanged}
                                        </p>
                                    ) : null}
                                    {args.record?.isBase === 1 ? (
                                        <p
                                            className="rounded border border-blue-300 bg-blue-50 px-3 py-2 text-sm text-blue-900 dark:border-blue-700 dark:bg-blue-950 dark:text-blue-100"
                                            role="note"
                                            data-testid={testId('base-notice')}
                                        >
                                            {t('admin.currency.base_edit_notice')}
                                        </p>
                                    ) : null}
                                </>
                            }
                            fields={[
                                { name: 'name', label: t('admin.currency.name'), max: limits.name },
                                {
                                    name: 'code',
                                    label: t('admin.currency.code'),
                                    max: limits.code,
                                    disabled: args.record?.isBase === 1,
                                },
                                { name: 'symbol', label: t('admin.currency.symbol'), max: limits.symbol },
                                {
                                    name: 'exchange_rate',
                                    label: t('admin.currency.exchange_rate'),
                                    numeric: true,
                                    disabled: args.record?.isBase === 1,
                                },
                                {
                                    name: 'precision',
                                    label: t('admin.currency.precision'),
                                    numeric: true,
                                    hint:
                                        args.record?.isBase === 1 ? t('admin.currency.base_precision_help') : undefined,
                                },
                                { name: 'thousands', label: t('admin.currency.thousands'), max: limits.thousands },
                                { name: 'sort', label: t('admin.currency.sort'), numeric: true },
                            ]}
                            switches={[
                                { name: 'symbol_first', label: t('admin.currency.symbol_first') },
                                {
                                    name: 'status',
                                    label: t('admin.currency.status'),
                                    disabled: args.record?.isBase === 1,
                                },
                            ]}
                        />
                    </>
                )}
            />
            <RebaseDialog open={rebasing} baseCode={baseCode} targets={targets} onClose={() => setRebasing(false)} />
        </>
    );
}

type RebaseDialogProps = { open: boolean; baseCode: string | null; targets: RebaseTarget[]; onClose: () => void };

/** The dialog changing the base currency: target, rate of the outgoing base, warning and confirmation. */
function RebaseDialog({ open, baseCode, targets, onClose }: RebaseDialogProps) {
    const t = useT();
    const dialog = useRef<HTMLDialogElement>(null);
    const form = useForm<{ target: string; old_base_rate: string; confirmed: boolean; opened_base: string }>({
        target: '',
        old_base_rate: '',
        confirmed: false,
        opened_base: '',
    });
    useEffect(() => {
        const element = dialog.current;
        if (!element) {
            return;
        }
        // WHY: test DOMs and old browsers lack showModal / close; the `open` attribute still shows the dialog there.
        if (open && !element.open) {
            if (typeof element.showModal === 'function') {
                element.showModal();
            } else {
                element.setAttribute('open', '');
            }
        } else if (!open && element.open) {
            if (typeof element.close === 'function') {
                element.close();
            } else {
                element.removeAttribute('open');
            }
        }
    }, [open]);
    // WHY: once the page shows another base, a rate given for the former one must not be sent again.
    const shownBase = useRef(baseCode);
    useEffect(() => {
        if (shownBase.current !== baseCode) {
            shownBase.current = baseCode;
            form.reset();
        }
    }, [baseCode, form]);
    // WHY: a confirmation given for one currency must not carry over to another one, and the rate belongs to the base
    // shown when it was suggested.
    const pick = (code: string) =>
        form.setData({
            target: code,
            old_base_rate: suggestedRate(targets, code),
            confirmed: false,
            opened_base: baseCode ?? '',
        });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${window.location.pathname}/rebase`, {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                onClose();
            },
        });
    };
    const ready = canSubmitRebase(form.data.target, form.data.old_base_rate, form.data.confirmed);
    return (
        <dialog
            ref={dialog}
            onCancel={(event) => {
                event.preventDefault();
                onClose();
            }}
            aria-labelledby={testId('rebase-heading')}
            data-testid={testId('rebase-modal')}
            className="m-auto w-full max-w-lg rounded-lg bg-white p-6 shadow-xl backdrop:bg-black/40 dark:bg-gray-800 dark:text-gray-100"
        >
            <form onSubmit={submit} noValidate className="space-y-4">
                <h2 id={testId('rebase-heading')} className="text-lg font-semibold">
                    {t('admin.currency.rebase_title')}
                </h2>
                <p className="text-sm">
                    {t('admin.currency.rebase_current_base')}:{' '}
                    <strong>{baseCode ?? t('admin.currency.base_none')}</strong>
                </p>
                <p
                    role="alert"
                    className="rounded border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
                    data-testid={testId('rebase-warning')}
                >
                    {t('admin.currency.rebase_warning')}
                </p>
                <FormField
                    id={testId('rebase-target')}
                    label={t('admin.currency.rebase_target')}
                    error={form.errors.target}
                    testId={testId('rebase-target')}
                >
                    <Select
                        id={testId('rebase-target')}
                        value={form.data.target}
                        options={[
                            { value: '', label: t('admin.currency.rebase_target_placeholder') },
                            ...targets.map((target) => ({
                                value: target.code,
                                label: `${target.name} (${target.code})`,
                            })),
                        ]}
                        invalid={Boolean(form.errors.target)}
                        onChange={pick}
                        testId={testId('rebase-target')}
                    />
                </FormField>
                <FormField
                    id={testId('rebase-old-rate-input')}
                    label={t('admin.currency.rebase_old_rate')}
                    hint={t('admin.currency.rebase_old_rate_help')}
                    error={form.errors.old_base_rate}
                    testId={testId('rebase-old-rate')}
                >
                    <Input
                        id={testId('rebase-old-rate-input')}
                        inputMode="decimal"
                        value={form.data.old_base_rate}
                        invalid={Boolean(form.errors.old_base_rate)}
                        onChange={(value) => form.setData('old_base_rate', value)}
                        testId={testId('rebase-old-rate-input')}
                    />
                </FormField>
                <label className="flex items-start gap-2 text-sm">
                    <input
                        type="checkbox"
                        checked={form.data.confirmed}
                        onChange={(event) => form.setData('confirmed', event.target.checked)}
                        data-testid={testId('rebase-confirm-check')}
                    />
                    <span>{t('admin.currency.rebase_confirm')}</span>
                </label>
                {form.errors.confirmed ? (
                    <p
                        role="alert"
                        className="text-sm text-red-600 dark:text-red-400"
                        data-testid={testId('rebase-confirm-error')}
                    >
                        {form.errors.confirmed}
                    </p>
                ) : null}
                <div className="flex justify-end gap-2">
                    <Button variant="secondary" onClick={onClose} testId={testId('rebase-cancel')}>
                        {t('action.confirm_cancel')}
                    </Button>
                    <Button
                        type="submit"
                        variant="danger"
                        busy={form.processing}
                        disabled={!ready}
                        testId={testId('rebase-submit')}
                    >
                        {t('admin.currency.rebase_submit')}
                    </Button>
                </div>
            </form>
        </dialog>
    );
}
