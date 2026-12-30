/**
 * What was ordered and what it comes to: the lines with their pictures, options and amounts, and the totals under them.
 * "Edit" turns the same card into inputs; every line and fee saves on its own.
 *
 * AI-DLC: unit shop-admin · story US-shop-admin-order-next-steps
 * @aidlc-unit shop-admin
 * @aidlc-story US-shop-admin-order-next-steps
 * @aidlc-story US-SADM-003
 * @aidlc-story US-SADM-order-attribute-display
 * @aidlc-story US-SADM-order-attribute-slug
 * @aidlc-story US-SADM-order-currency-display
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { useCallback, useRef, useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, EmptyState } from '@gp247-core/components/Card';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { Icon } from '@gp247-core/components/Icon';
import { Thumb } from '@gp247-core/components/Thumb';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { FeeRow, FEES, LinesEditor, type Unsaved } from './EditBlocks';
import type { PickedGroup } from './lines';

const TEST = 'shop-admin-order';

type OptionView = { group: string; value: string; addPrice: string | null; slug: string | null };

/** A line of the order as the server sends it. */
export type LineView = {
    id: string;
    productId: string;
    name: string;
    sku: string;
    /** Picture of the product as it is now; none once the product is deleted. */
    image: string | null;
    qty: string;
    price: string;
    totalPrice: string;
    tax: string;
    priceValue: string;
    taxValue: string;
    attributes: OptionView[];
    options: Record<string, string>;
};

/** A row of the totals: as shown, and as a number. */
export type TotalView = { code: string; amount: string; value: string };

/** Rows about money that moved; the payment card shows them. */
const MONEY = ['received', 'balance'];

/** Whether `code` is a fee typed by hand. */
function isFee(code: string): code is (typeof FEES)[number] {
    return (FEES as readonly string[]).includes(code);
}

type Props = {
    base: string;
    storeId: string;
    currency: string;
    lines: LineView[];
    totals: TotalView[];
    /** Attribute groups of each product as it is now. */
    optionGroups: Record<string, PickedGroup[]>;
    errors: FieldErrors;
    editable: boolean;
};

/** The products card. */
export function OrderProducts({ base, storeId, currency, lines, totals, optionGroups, errors, editable }: Props) {
    const t = useT();
    const [wanted, setWanted] = useState(false);
    const editing = editable && wanted;
    const [leaving, setLeaving] = useState(false);
    const unsaved = useRef(new Set<string>());
    const report = useCallback<Unsaved>((part, open) => {
        unsaved.current[open ? 'add' : 'delete'](part);
    }, []);
    const toggle = () => {
        if (editing && unsaved.current.size > 0) {
            setLeaving(true);
        } else {
            setWanted(!editing);
        }
    };
    return (
        <Card
            title={t('order.product')}
            flush
            testId={`${TEST}-items`}
            actions={
                editable ? (
                    <Button
                        variant="secondary"
                        size="sm"
                        aria-label={`${t(editing ? 'admin.order.edit_done' : 'action.edit')}: ${t('order.product')}`}
                        onClick={toggle}
                        testId={`${TEST}-items-edit`}
                    >
                        <Icon name={editing ? 'check' : 'edit'} className="size-4" />
                        {t(editing ? 'admin.order.edit_done' : 'action.edit')}
                    </Button>
                ) : null
            }
        >
            {editing ? (
                <div data-testid={`${TEST}-edit`}>
                    <LinesEditor
                        onUnsaved={report}
                        base={base}
                        storeId={storeId}
                        errors={errors}
                        lines={lines.map((line) => ({
                            id: line.id,
                            name: line.name,
                            image: line.image,
                            qty: line.qty,
                            priceValue: line.priceValue,
                            taxValue: line.taxValue,
                            options: line.options,
                            groups: optionGroups[line.productId] ?? [],
                        }))}
                    />
                </div>
            ) : lines.length === 0 ? (
                <EmptyState message={t('admin.order.no_product')} testId={`${TEST}-items-empty`} />
            ) : (
                <LineTable lines={lines} />
            )}
            <div
                className="border-t border-gray-200 p-4 dark:border-gray-700"
                data-testid={editing ? `${TEST}-edit-fees` : undefined}
            >
                <div className="ml-auto max-w-sm space-y-2 text-sm tabular-nums" data-testid={`${TEST}-totals`}>
                    {errors.value ? (
                        <p
                            className="text-red-600 dark:text-red-400"
                            role="alert"
                            data-testid={`${TEST}-edit-fee-error`}
                        >
                            {errors.value}
                        </p>
                    ) : null}
                    {totals
                        .filter((row) => !MONEY.includes(row.code))
                        .map((row) =>
                            editing && isFee(row.code) ? (
                                <FeeRow
                                    key={`${row.code}:${row.value}`}
                                    base={base}
                                    code={row.code}
                                    stored={row.value}
                                    onUnsaved={report}
                                />
                            ) : (
                                <TotalRow key={row.code} row={row} currency={currency} />
                            ),
                        )}
                </div>
            </div>
            <ConfirmDialog
                open={leaving}
                message={t('admin.order.leave_unsaved')}
                confirmLabel={t('admin.order.discard')}
                cancelLabel={t('admin.order.keep_editing')}
                onConfirm={() => {
                    setLeaving(false);
                    setWanted(false);
                }}
                onCancel={() => setLeaving(false)}
                testId={`${TEST}-items-leave`}
            />
        </Card>
    );
}

/** One row of the totals; the total of the order stands out. */
function TotalRow({ row, currency }: { row: TotalView; currency: string }) {
    const t = useT();
    const last = row.code === 'total';
    return (
        <dl
            className={`flex justify-between gap-4 ${last ? 'border-t border-gray-200 pt-2 text-lg font-bold dark:border-gray-700' : ''}`}
            data-testid={`${TEST}-total-${row.code}`}
        >
            <dt className={last ? undefined : 'text-gray-600 dark:text-gray-300'}>{t(`order.totals.${row.code}`)}</dt>
            <dd>
                {row.code === 'discount' && row.value !== '0' ? '−' : ''}
                {row.amount} {currency}
            </dd>
        </dl>
    );
}

/** The lines as they read. */
function LineTable({ lines }: { lines: LineView[] }) {
    const t = useT();
    return (
        <div className="overflow-x-auto">
            <table className="stack-table">
                <thead>
                    <tr>
                        <th scope="col">{t('order.product')}</th>
                        <th scope="col" className="end">
                            {t('admin.order.price')}
                        </th>
                        <th scope="col" className="end">
                            {t('admin.order.qty')}
                        </th>
                        <th scope="col" className="end">
                            {t('order.totals.tax')}
                        </th>
                        <th scope="col" className="end">
                            {t('order.total')}
                        </th>
                    </tr>
                </thead>
                <tbody>
                    {lines.map((line) => (
                        <tr key={line.id} data-testid={`${TEST}-item`}>
                            <td>
                                <div className="flex gap-3">
                                    <Thumb src={line.image} testId={`${TEST}-item-image`} />
                                    <div className="min-w-0">
                                        <p className="font-semibold">{line.name}</p>
                                        <p className="text-gray-500 dark:text-gray-400">{line.sku}</p>
                                        {line.attributes.map((option) => (
                                            <p
                                                key={option.group}
                                                className="text-gray-600 dark:text-gray-300"
                                                data-testid="shop-admin-order-item-attribute"
                                            >
                                                {option.group}: {option.value}
                                                {option.addPrice ? ` (+${option.addPrice})` : ''}
                                                {option.slug ? (
                                                    <span
                                                        className="ml-1 text-gray-500 dark:text-gray-400"
                                                        data-testid="shop-admin-order-item-attribute-slug"
                                                    >
                                                        ({option.slug})
                                                    </span>
                                                ) : null}
                                            </p>
                                        ))}
                                    </div>
                                </div>
                            </td>
                            <td className="end" data-label={t('admin.order.price')}>
                                {line.price}
                            </td>
                            <td className="end" data-label={t('admin.order.qty')}>
                                {line.qty}
                            </td>
                            <td className="end" data-label={t('order.totals.tax')}>
                                {line.tax}
                            </td>
                            <td className="end font-semibold" data-label={t('order.total')}>
                                {line.totalPrice}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
