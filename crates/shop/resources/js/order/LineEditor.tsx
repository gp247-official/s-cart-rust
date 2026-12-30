/**
 * One order line being added or changed: product search (new lines), options of each attribute group, quantity, price
 * and tax, with the stock warning of the create screen.
 *
 * AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-order-item-attribute-select
 * @aidlc-story US-SADM-order-create-stock-feedback
 */

import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';
import { lineFor, optionChoices, overStock, withOption, type DraftLine, type PickedProduct } from './lines';

type Props = {
    line: DraftLine;
    index: number;
    searchUrl: string | null;
    taxLabel: string;
    onChange: (line: DraftLine) => void;
    onRemove?: () => void;
    testId: string;
};

/** Product search of the picker. */
async function search(url: string, term: string): Promise<PickedProduct[]> {
    const response = await fetch(`${url}${url.includes('?') ? '&' : '?'}term=${encodeURIComponent(term)}`, {
        headers: { Accept: 'application/json' },
        credentials: 'same-origin',
    });
    return response.ok ? ((await response.json()) as PickedProduct[]) : [];
}

/** The line editor. */
export function LineEditor({ line, index, searchUrl, taxLabel, onChange, onRemove, testId }: Props) {
    const t = useT();
    const [term, setTerm] = useState('');
    const [found, setFound] = useState<PickedProduct[] | null>(null);
    const warn = overStock(line.qty, line.product);
    return (
        <div
            className="space-y-2 rounded border border-gray-200 dark:border-gray-700 p-3"
            data-testid={`${testId}-${index}`}
        >
            {searchUrl && !line.productId ? (
                <div className="flex gap-2">
                    <Input
                        id={`line-${index}-search`}
                        value={term}
                        placeholder={t('admin.order.select_product')}
                        aria-label={t('admin.order.select_product')}
                        onChange={setTerm}
                        testId={`${testId}-${index}-search`}
                    />
                    <Button
                        variant="secondary"
                        onClick={() => void search(searchUrl, term).then(setFound)}
                        testId={`${testId}-${index}-find`}
                    >
                        {t('admin.order.select_product')}
                    </Button>
                </div>
            ) : (
                <p className="text-sm font-medium">{line.name}</p>
            )}
            {found?.length === 0 && !line.productId ? (
                <p className="text-sm text-gray-500 dark:text-gray-400">{t('admin.order.no_match')}</p>
            ) : null}
            {found && found.length > 0 && !line.productId ? (
                <ul className="max-h-40 overflow-auto text-sm">
                    {found.map((product) => (
                        <li key={product.id}>
                            <button
                                type="button"
                                className="text-brand-700 dark:text-brand-300 hover:underline"
                                onClick={() => {
                                    setFound(null);
                                    onChange(lineFor(product));
                                }}
                                data-testid={`${testId}-${index}-pick`}
                            >
                                {product.sku} — {product.name}
                            </button>
                        </li>
                    ))}
                </ul>
            ) : null}
            {line.product?.attributes.map((group) => (
                <Select
                    key={group.groupId}
                    id={`line-${index}-option-${group.groupId}`}
                    value={line.options[group.groupId] ?? ''}
                    aria-label={group.groupName}
                    options={optionChoices(group, line.options[group.groupId], t('admin.order.choose_option'))}
                    onChange={(name) => onChange(withOption(line, group.groupId, name))}
                    testId={`${testId}-${index}-option`}
                />
            ))}
            <div className="grid grid-cols-3 gap-2">
                {(
                    [
                        ['qty', t('admin.order.qty')],
                        ['price', t('admin.order.price')],
                        ['tax', taxLabel],
                    ] as const
                ).map(([name, label]) => (
                    <FormField
                        key={name}
                        id={`line-${index}-${name}`}
                        label={label}
                        testId={`${testId}-${index}-${name}`}
                    >
                        <Input
                            id={`line-${index}-${name}`}
                            inputMode="decimal"
                            value={line[name]}
                            onChange={(value) => onChange({ ...line, [name]: value })}
                            testId={`${testId}-${index}-${name}`}
                        />
                    </FormField>
                ))}
            </div>
            {warn ? (
                <p
                    className="text-sm text-red-600 dark:text-red-400"
                    data-testid={`shop-admin-order-create-stock-warning-${index}`}
                >
                    {t('admin.order.stock_warning')}
                </p>
            ) : null}
            {onRemove ? (
                <Button variant="ghost" onClick={onRemove} testId={`${testId}-${index}-remove`}>
                    {t('action.delete')}
                </Button>
            ) : null}
        </div>
    );
}
