/**
 * Pure helpers of order lines on the admin screens (US-SADM-order-item-attribute-select,
 * US-SADM-order-create-stock-feedback): the price suggested for the chosen options, its change when an option changes,
 * and the client-side stock warning (the server decides).
 *
 * AI-DLC: unit shop-admin · story US-SADM-order-item-attribute-select
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-order-item-attribute-select
 * @aidlc-story US-SADM-order-create-stock-feedback
 */

/** An option of an attribute group. */
export type PickedOption = { name: string; addPrice: string };
/** An attribute group of a product. */
export type PickedGroup = { groupId: string; groupName: string; options: PickedOption[] };
/** A product the picker returns. */
export type PickedProduct = {
    id: string;
    sku: string;
    name: string;
    price: string;
    stock: string;
    buyOutOfStock: boolean;
    taxRate: string;
    attributes: PickedGroup[];
};

/** A line being edited. */
export type DraftLine = {
    productId: string;
    name: string;
    qty: string;
    price: string;
    tax: string;
    options: Record<string, string>;
    product: PickedProduct | null;
};

/** A line without a product yet. */
export const EMPTY_LINE: DraftLine = {
    productId: '',
    name: '',
    qty: '1',
    price: '0',
    tax: '0',
    options: {},
    product: null,
};

const cents = (value: string) => Math.round(Number(value || '0') * 100);
const money = (value: number) => (value / 100).toFixed(2);

/** Extra price of `name` in `group`, in cents. */
export function addPriceOf(groups: PickedGroup[], group: string, name: string | undefined): number {
    const option = groups.find((g) => g.groupId === group)?.options.find((o) => o.name === name);
    return cents(option?.addPrice ?? '0');
}

/** `price` after the option of `group` changes from `from` to `to`: it moves by the difference of extra prices. */
export function movedPrice(
    price: string,
    groups: PickedGroup[],
    group: string,
    from: string | undefined,
    to: string,
): string {
    const delta = addPriceOf(groups, group, to) - addPriceOf(groups, group, from);
    return delta === 0 ? price : money(cents(price) + delta);
}

/** Choices of `group`: an empty one while nothing is chosen, and the stored name when the product no longer has it. */
export function optionChoices(
    group: PickedGroup,
    chosen: string | undefined,
    emptyLabel: string,
): { value: string; label: string }[] {
    const choices = group.options.map((o) => ({ value: o.name, label: `${group.groupName}: ${o.name}` }));
    if (!chosen) return [{ value: '', label: `${group.groupName}: ${emptyLabel}` }, ...choices];
    return group.options.some((o) => o.name === chosen)
        ? choices
        : [{ value: chosen, label: `${group.groupName}: ${chosen}` }, ...choices];
}

/** A new line for `product`: first option of each group chosen, price with their extra prices. */
export function lineFor(product: PickedProduct): DraftLine {
    const options: Record<string, string> = {};
    let price = cents(product.price);
    for (const group of product.attributes) {
        const first = group.options[0];
        if (first) {
            options[group.groupId] = first.name;
            price += cents(first.addPrice);
        }
    }
    return {
        productId: product.id,
        name: product.name,
        qty: '1',
        price: money(price),
        tax: product.taxRate,
        options,
        product,
    };
}

/** `line` with option `name` chosen in `group`; the price stays editable. */
export function withOption(line: DraftLine, group: string, name: string): DraftLine {
    const price = movedPrice(line.price, line.product?.attributes ?? [], group, line.options[group], name);
    return { ...line, options: { ...line.options, [group]: name }, price };
}

/** Position of form line `index` among the posted ones (lines without a product are not posted); `-1` when left out. */
export function postedIndex(lines: DraftLine[], index: number): number {
    return lines[index]?.productId ? lines.slice(0, index).filter((line) => line.productId).length : -1;
}

/** Whether the shop refuses `qty` of a product with `stock` on hand. */
export function overStock(qty: string, product: PickedProduct | null): boolean {
    if (!product || product.buyOutOfStock) return false;
    return Number(qty || '0') > Number(product.stock || '0');
}
