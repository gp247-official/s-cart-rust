/**
 * Parts that change an order that is not finalized (US-SADM-order-finalized-lock hides them on a finalized order; the
 * server refuses anyway): the shipping / discount / other fee rows, and the lines — change, remove, add. Each part starts
 * again from the stored values after they change, so saving one keeps what is being typed in the others.
 *
 * AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-order-audit-trail
 * @aidlc-story US-SADM-order-discount-pre-tax
 * @aidlc-story US-SADM-order-item-attribute-select
 * @aidlc-story US-shop-admin-order-next-steps
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { useEffect, useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { Thumb } from '@gp247-core/components/Thumb';
import { useT } from '@gp247-core/lib/i18n';
import type { FieldErrors } from '@gp247-core/lib/types';
import { LineEditor } from './LineEditor';
import { EMPTY_LINE, movedPrice, optionChoices, type DraftLine, type PickedGroup } from './lines';
import type { OrderFormInfo } from './OrderForm';
import { usePost } from './usePost';

const TEST = 'shop-admin-order-edit';

/** Contact fields an administrator may change (the email stays read-only, as in S-Cart). */
const CONTACT = ['first_name', 'last_name', 'phone', 'company'];

/** Contact fields to show: those the shop asks for, and those the order already has. */
export function contactFields(form: OrderFormInfo, header: Record<string, string>): string[] {
    return CONTACT.filter((name) => form.contact.some((field) => field.name === name) || (header[name] ?? '') !== '');
}

/** A stored line as the form changes it. */
export type EditLine = {
    id: string;
    name: string;
    image: string | null;
    qty: string;
    priceValue: string;
    taxValue: string;
    /** Option chosen in each attribute group. */
    options: Record<string, string>;
    /** Attribute groups of the product as it is now. */
    groups: PickedGroup[];
};

/**
 * What saving a line posts: the tax only when it was typed (it follows the quantity and price otherwise), the options
 * only when they changed or the stored line has none (the server then asks to complete it).
 */
export function lineChange(line: EditLine, stored: EditLine): Record<string, string | Record<string, string>> {
    const change: Record<string, string | Record<string, string>> = {
        detail_id: line.id,
        qty: line.qty,
        price: line.priceValue,
    };
    if (line.taxValue !== stored.taxValue) change.tax = line.taxValue;
    const changed = line.groups.some(
        (group) => (line.options[group.groupId] ?? '') !== (stored.options[group.groupId] ?? ''),
    );
    if (changed) {
        change.options = Object.fromEntries(
            line.groups
                .filter((group) => line.options[group.groupId])
                .map((group) => [group.groupId, line.options[group.groupId] ?? '']),
        );
    }
    return change;
}

/** The rows of the totals that are typed by hand. */
export const FEES = ['shipping', 'discount', 'other_fee'] as const;

/** Told by each part of the editor whether it holds something typed and not saved. */
export type Unsaved = (part: string, unsaved: boolean) => void;

/** Reports `unsaved` for `part` while it is on screen. */
function useUnsaved(report: Unsaved, part: string, unsaved: boolean) {
    useEffect(() => {
        report(part, unsaved);
        return () => report(part, false);
    }, [report, part, unsaved]);
}

type FeeProps = { base: string; code: (typeof FEES)[number]; stored: string; onUnsaved: Unsaved };

/** One fee of the totals, saved on its own. */
export function FeeRow({ base, code, stored, onUnsaved }: FeeProps) {
    const t = useT();
    const [value, setValue] = useState(stored);
    useUnsaved(onUnsaved, `fee-${code}`, value !== stored);
    const { busy, post } = usePost();
    return (
        <div className="flex items-end justify-end gap-2">
            <div className="min-w-0 flex-1">
                <FormField id={`fee-${code}`} label={t(`order.totals.${code}`)} testId={`${TEST}-fee-${code}`}>
                    <Input
                        id={`fee-${code}`}
                        inputMode="decimal"
                        value={value}
                        onChange={setValue}
                        testId={`${TEST}-fee-${code}`}
                    />
                </FormField>
            </div>
            <Button
                variant="secondary"
                disabled={busy || value === stored}
                onClick={() => post(`${base}/total`, { code, value: value || '0' })}
                testId={`${TEST}-fee-${code}-save`}
            >
                {t('action.save')}
            </Button>
        </div>
    );
}

/** One stored line. */
function LineRow({ base, line, onUnsaved }: { base: string; line: EditLine; onUnsaved: Unsaved }) {
    const t = useT();
    const [draft, setDraft] = useState(line);
    const unsaved = JSON.stringify(draft) !== JSON.stringify(line);
    useUnsaved(onUnsaved, `line-${line.id}`, unsaved);
    const { busy, post } = usePost();
    const cell = (key: 'qty' | 'priceValue' | 'taxValue', name: string, label: string) => (
        <FormField id={`${name}-${line.id}`} label={label} testId={`${TEST}-line-${name}`}>
            <Input
                id={`${name}-${line.id}`}
                inputMode="decimal"
                value={draft[key]}
                onChange={(value) => setDraft({ ...draft, [key]: value })}
                testId={`${TEST}-line-${name}`}
            />
        </FormField>
    );
    return (
        <li className="space-y-3 p-4 text-sm" data-testid={`${TEST}-line`}>
            <div className="flex items-center gap-3">
                <Thumb src={line.image} />
                <span className="min-w-0 flex-1 font-semibold wrap-anywhere">{line.name}</span>
            </div>
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
                {cell('qty', 'qty', t('admin.order.qty'))}
                {cell('priceValue', 'price', t('admin.order.price'))}
                {cell('taxValue', 'tax', t('order.totals.tax'))}
                {line.groups.map((group) => {
                    const chosen = draft.options[group.groupId];
                    return (
                        <FormField
                            key={group.groupId}
                            id={`option-${line.id}-${group.groupId}`}
                            label={group.groupName}
                            testId={`${TEST}-line-option`}
                        >
                            <Select
                                id={`option-${line.id}-${group.groupId}`}
                                value={chosen ?? ''}
                                options={optionChoices(group, chosen, t('admin.order.choose_option'))}
                                onChange={(name) =>
                                    setDraft({
                                        ...draft,
                                        options: { ...draft.options, [group.groupId]: name },
                                        // WHY no change when nothing was chosen: the stored price already holds what was sold.
                                        priceValue: chosen
                                            ? movedPrice(draft.priceValue, line.groups, group.groupId, chosen, name)
                                            : draft.priceValue,
                                    })
                                }
                                testId={`${TEST}-line-option`}
                            />
                        </FormField>
                    );
                })}
            </div>
            <div className="flex flex-wrap gap-2">
                <Button
                    variant={unsaved ? 'primary' : 'secondary'}
                    size="sm"
                    disabled={busy}
                    onClick={() => post(`${base}/item`, lineChange(draft, line))}
                    testId={`${TEST}-line-save`}
                >
                    {t('action.save')}
                </Button>
                <Button
                    variant="danger"
                    size="sm"
                    disabled={busy}
                    onClick={() => post(`${base}/item/${line.id}/delete`)}
                    testId={`${TEST}-line-remove`}
                >
                    <Icon name="trash" className="size-4" />
                    {t('action.delete')}
                </Button>
            </div>
        </li>
    );
}

type LinesProps = {
    base: string;
    storeId: string;
    lines: EditLine[];
    errors: FieldErrors;
    onUnsaved: Unsaved;
};

/** The lines as they are changed, and one being added. */
export function LinesEditor({ base, storeId, lines, errors, onUnsaved }: LinesProps) {
    const t = useT();
    const [adding, setAdding] = useState<DraftLine | null>(null);
    useUnsaved(onUnsaved, 'new', !!adding?.productId);
    const { busy, post } = usePost();
    const search = `${base.replace(/\/detail\/[^/]+$/, '')}/product_search?store_id=${encodeURIComponent(storeId)}`;
    const refused = ['product_id', 'options', 'qty', 'price', 'tax', 'tax_rate']
        .map((key) => errors[key])
        .filter(Boolean);
    const add = (line: DraftLine) =>
        post(
            `${base}/item`,
            {
                product_id: line.productId,
                qty: line.qty,
                price: line.price,
                tax_rate: line.tax,
                name: line.name,
                options: line.options,
            },
            { onSuccess: () => setAdding(null) },
        );
    return (
        <div data-testid={`${TEST}-lines`}>
            {refused.map((message, index) => (
                <p
                    key={index}
                    className="px-4 pt-3 text-sm text-red-600 dark:text-red-400"
                    role="alert"
                    data-testid={`${TEST}-line-error`}
                >
                    {message}
                </p>
            ))}
            <ul className="divide-y divide-gray-200 dark:divide-gray-700">
                {lines.map((line) => (
                    <LineRow key={JSON.stringify(line)} base={base} line={line} onUnsaved={onUnsaved} />
                ))}
            </ul>
            <div className="space-y-3 border-t border-gray-200 p-4 dark:border-gray-700">
                {adding ? (
                    <>
                        <LineEditor
                            line={adding}
                            index={0}
                            searchUrl={search}
                            taxLabel={t('admin.order.tax_rate')}
                            onChange={setAdding}
                            testId={`${TEST}-new`}
                        />
                        <div className="flex flex-wrap gap-2">
                            <Button
                                onClick={() => add(adding)}
                                disabled={busy || !adding.productId}
                                testId={`${TEST}-new-save`}
                            >
                                {t('admin.order.add_product')}
                            </Button>
                            <Button variant="ghost" onClick={() => setAdding(null)} testId={`${TEST}-new-cancel`}>
                                {t('action.confirm_cancel')}
                            </Button>
                        </div>
                    </>
                ) : (
                    <Button variant="secondary" onClick={() => setAdding(EMPTY_LINE)} testId={`${TEST}-add`}>
                        <Icon name="plus" className="size-4" />
                        {t('admin.order.add_product')}
                    </Button>
                )}
            </div>
        </div>
    );
}
