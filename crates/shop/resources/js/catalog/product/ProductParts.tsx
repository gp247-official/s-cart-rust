/**
 * Repeating parts of the product form: further images, variants with their slug (US-SADM-product-attribute-slug)
 * and the members of a combo or group, found by sku or URL among the store's products.
 *
 * AI-DLC: unit shop-admin · story US-SADM-001
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-001
 * @aidlc-story US-SADM-product-attribute-slug
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { useRef, useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Input, Select } from '@gp247-core/components/fields';
import { MoneyInput } from '@gp247-core/components/MoneyInput';
import { MediaPicker } from '@gp247-core/components/MediaPicker';
import { useT } from '@gp247-core/lib/i18n';
import { type MemberRow, type VariantRow } from './types';

type Errors = Partial<Record<string, string>>;

/** `rows` without row `index`. */
export function without<T>(rows: T[], index: number): T[] {
    return rows.filter((_, position) => position !== index);
}

/** `rows` with row `index` changed. */
export function changed<T>(rows: T[], index: number, change: Partial<T>): T[] {
    return rows.map((row, position) => (position === index ? { ...row, ...change } : row));
}

type ImagesProps = {
    /** Store of the product, whose folder new pictures go to. */
    store: string;
    /** The product's store is still to be chosen. */
    awaitingStore: boolean;
    images: string[];
    errors: Errors;
    maxLength: number;
    disabled: boolean;
    label: (key: string) => string;
    onChange: (images: string[]) => void;
};

/** Further images of a product. */
export function ImageList({ store, awaitingStore, images, errors, maxLength, disabled, label, onChange }: ImagesProps) {
    const t = useT();
    return (
        <div className="space-y-2" data-testid="shop-admin-product-form-images">
            {images.map((image, index) => (
                <div key={index} className="flex flex-wrap items-end gap-2">
                    <div className="flex-1">
                        <MediaPicker
                            category="product"
                            store={store}
                            awaitingStore={awaitingStore}
                            id={`product-image-${index}`}
                            label={`${label('product.image')} ${index + 2}`}
                            value={image}
                            error={errors[`images.${index}`]}
                            maxLength={maxLength}
                            disabled={disabled}
                            onChange={(value) =>
                                onChange(images.map((old, position) => (position === index ? value : old)))
                            }
                            testId={`shop-admin-product-form-image-${index}`}
                        />
                    </div>
                    <Button
                        variant="ghost"
                        onClick={() => onChange(without(images, index))}
                        testId={`shop-admin-product-form-image-${index}-remove`}
                    >
                        {t('admin.catalog.remove_line')}
                    </Button>
                </div>
            ))}
            {disabled ? null : (
                <Button
                    variant="secondary"
                    onClick={() => onChange([...images, ''])}
                    testId="shop-admin-product-form-image-add"
                >
                    {t('admin.catalog.add_line')}
                </Button>
            )}
        </div>
    );
}

type VariantsProps = {
    rows: VariantRow[];
    groups: { id: string; name: string }[];
    suggestions: Record<string, string[]>;
    currency: string | null;
    errors: Errors;
    disabled: boolean;
    onChange: (rows: VariantRow[]) => void;
};

/** Variants of a single product: group, value, surcharge, slug (with the group's slugs suggested) and sort. */
export function VariantList({ rows, groups, suggestions, currency, errors, disabled, onChange }: VariantsProps) {
    const t = useT();
    const options = [{ value: '', label: '—' }, ...groups.map((group) => ({ value: group.id, label: group.name }))];
    return (
        <div className="space-y-3" data-testid="shop-admin-product-form-variants">
            {rows.map((row, index) => {
                const at = (field: string) => errors[`variants.${index}.${field}`];
                const set = (change: Partial<VariantRow>) => onChange(changed(rows, index, change));
                const listId = `variant-slugs-${index}`;
                return (
                    <div
                        key={index}
                        className="grid grid-cols-2 gap-2 border-b border-gray-200 pb-3 last:border-0 sm:grid-cols-[1fr_1fr_8rem_1fr_5rem_auto] dark:border-gray-700"
                        data-testid="shop-admin-product-variant"
                    >
                        <Select
                            id={`variant-${index}-group`}
                            aria-label={t('admin.menu_titles.attribute_group')}
                            value={row.attribute_group_id}
                            options={options}
                            disabled={disabled}
                            invalid={Boolean(at('attribute_group_id'))}
                            onChange={(value) => set({ attribute_group_id: value })}
                            testId={`shop-admin-product-variant-${index}-group`}
                        />
                        <Input
                            id={`variant-${index}-name`}
                            aria-label={t('admin.product.add_attribute_place')}
                            value={row.name}
                            placeholder={t('admin.product.add_attribute_place')}
                            disabled={disabled}
                            invalid={Boolean(at('name'))}
                            onChange={(value) => set({ name: value })}
                            testId={`shop-admin-product-variant-${index}-name`}
                        />
                        <MoneyInput
                            id={`variant-${index}-price`}
                            label={t('admin.product.surcharge')}
                            value={row.add_price}
                            currency={currency}
                            disabled={disabled}
                            invalid={Boolean(at('add_price'))}
                            onChange={(value) => set({ add_price: value })}
                            testId={`shop-admin-product-variant-${index}-price`}
                        />
                        <div>
                            <Input
                                id={`variant-${index}-slug`}
                                aria-label={'Slug'}
                                value={row.slug}
                                list={listId}
                                placeholder="slug"
                                disabled={disabled}
                                invalid={Boolean(at('slug'))}
                                onChange={(value) => set({ slug: value })}
                                testId="shop-admin-product-variant-slug"
                            />
                            <datalist id={listId}>
                                {(suggestions[row.attribute_group_id] ?? []).map((slug) => (
                                    <option key={slug} value={slug} />
                                ))}
                            </datalist>
                        </div>
                        <Input
                            id={`variant-${index}-sort`}
                            aria-label={t('admin.sort_position')}
                            value={row.sort}
                            inputMode="numeric"
                            disabled={disabled}
                            invalid={Boolean(at('sort'))}
                            onChange={(value) => set({ sort: value })}
                            testId={`shop-admin-product-variant-${index}-sort`}
                        />
                        <Button
                            variant="ghost"
                            onClick={() => onChange(without(rows, index))}
                            testId={`shop-admin-product-variant-${index}-remove`}
                        >
                            {t('admin.catalog.remove_line')}
                        </Button>
                    </div>
                );
            })}
            {disabled ? null : (
                <Button
                    variant="secondary"
                    onClick={() =>
                        onChange([...rows, { attribute_group_id: '', name: '', add_price: '0', slug: '', sort: '0' }])
                    }
                    testId="shop-admin-product-variant-add"
                >
                    {t('admin.product.add_attribute')}
                </Button>
            )}
        </div>
    );
}

type MembersProps = {
    field: 'build' | 'group';
    rows: MemberRow[];
    searchUrl: string;
    store: string;
    except: string | null;
    withQuantity: boolean;
    errors: Errors;
    disabled: boolean;
    onChange: (rows: MemberRow[]) => void;
};

/** Members of a combo (with quantities) or of a group, added from a search of the store's products. */
export function MemberList({
    field,
    rows,
    searchUrl,
    store,
    except,
    withQuantity,
    errors,
    disabled,
    onChange,
}: MembersProps) {
    const t = useT();
    const [keyword, setKeyword] = useState('');
    const [found, setFound] = useState<{ value: string; label: string }[]>([]);
    const latest = useRef(0);
    const search = async (value: string) => {
        setKeyword(value);
        // WHY: answers may arrive out of order; only the answer to the last keystroke is shown.
        const request = ++latest.current;
        if (value.trim().length < 2) {
            setFound([]);
            return;
        }
        const query = new URLSearchParams({ q: value.trim(), store, ...(except ? { except } : {}) });
        try {
            const response = await fetch(`${searchUrl}?${query.toString()}`, {
                headers: { Accept: 'application/json' },
                credentials: 'same-origin',
            });
            const answer = response.ok ? ((await response.json()) as { value: string; label: string }[]) : [];
            if (request === latest.current) {
                setFound(answer);
            }
        } catch {
            if (request === latest.current) {
                setFound([]);
            }
        }
    };
    const testId = `shop-admin-product-form-${field}`;
    return (
        <div className="space-y-2" data-testid={testId}>
            {errors[`composition.${field}`] ? (
                <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                    {errors[`composition.${field}`]}
                </p>
            ) : null}
            {rows.map((row, index) => {
                const error =
                    errors[`composition.${field}.${index}.product_id`] ??
                    errors[`composition.${field}.${index}.quantity`];
                return (
                    <div
                        key={`${row.product_id}-${index}`}
                        className="flex items-center gap-2"
                        data-testid={`${testId}-row`}
                    >
                        <span className="flex-1 text-sm">{row.sku}</span>
                        {withQuantity ? (
                            <Input
                                id={`${field}-${index}-quantity`}
                                value={row.quantity}
                                inputMode="decimal"
                                disabled={disabled}
                                invalid={Boolean(error)}
                                onChange={(value) => onChange(changed(rows, index, { quantity: value }))}
                                testId={`${testId}-${index}-quantity`}
                            />
                        ) : null}
                        <Button
                            variant="ghost"
                            onClick={() => onChange(without(rows, index))}
                            testId={`${testId}-${index}-remove`}
                        >
                            {t('admin.catalog.remove_line')}
                        </Button>
                        {error ? (
                            <span role="alert" className="text-sm text-red-600 dark:text-red-400">
                                {error}
                            </span>
                        ) : null}
                    </div>
                );
            })}
            {disabled ? null : (
                <div className="space-y-1">
                    <Input
                        id={`${field}-search`}
                        value={keyword}
                        placeholder={t('admin.catalog.search_product')}
                        onChange={(value) => void search(value)}
                        testId={`${testId}-search`}
                    />
                    {found.map((option) => (
                        <button
                            key={option.value}
                            type="button"
                            className="block w-full rounded px-2 py-1 text-left text-sm hover:bg-gray-100 dark:hover:bg-gray-800"
                            onClick={() => {
                                onChange([...rows, { product_id: option.value, quantity: '1', sku: option.label }]);
                                setFound([]);
                                setKeyword('');
                            }}
                            data-testid={`${testId}-candidate`}
                        >
                            {option.label}
                        </button>
                    ))}
                </div>
            )}
        </div>
    );
}
