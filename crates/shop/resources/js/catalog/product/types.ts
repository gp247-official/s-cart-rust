/**
 * Shapes of the product form (`shop::catalog/ProductForm`): the props the server sends and the data the form posts.
 * The server decides which fields exist (`gates`) and checks every value; these helpers only prepare the form.
 *
 * AI-DLC: unit shop-admin · story US-SADM-001
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-001
 * @aidlc-story US-SADM-product-field-config-scope
 * @aidlc-adr ADR-shop-admin-product-field-gates
 */

import type { CustomFieldView } from '@gp247-core/components/CustomFields';
import { type SelectOption } from '@gp247-core/components/fields';
import { type TabLanguage } from '@gp247-core/components/LanguageTabs';
import { seoFormValue, type SeoPanelState, type SeoPanelValue } from '@gp247-front/components/seoPreview';
import { type ParentChoice } from '../tree';

/** Texts of one language. */
export type ProductText = { name: string; keyword: string; description: string; content: string };

/** A variant row. */
export type VariantRow = { attribute_group_id: string; name: string; add_price: string; slug: string; sort: string };

/** A combo component or group member row. */
export type MemberRow = { product_id: string; quantity: string; sku: string };

/** The stored product, as the server shows it. */
export type ProductDetail = {
    id: string;
    kind: string;
    sku: string;
    alias: string;
    image: string;
    brandId: string;
    supplierId: string;
    taxId: string;
    productType: string;
    price: string;
    cost: string;
    stock: string;
    sold: string;
    minimum: string;
    weightClass: string;
    weight: string;
    lengthClass: string;
    length: string;
    width: string;
    height: string;
    status: string;
    approve: string;
    sort: string;
    dateAvailable: string;
    storeId: string;
    descriptions: Record<string, ProductText>;
    categories: string[];
    images: string[];
    variants: { attributeGroupId: string; name: string; addPrice: string; slug: string; sort: string }[];
    build: { productId: string; quantity: string; sku: string }[];
    group: { productId: string; quantity: string; sku: string }[];
    promotion: { price: string; dateStart: string; dateEnd: string } | null;
    downloadPath: string;
    tags: string;
};

/** One configuration switch. */
export type Gate = { enabled: boolean; required: boolean };

/** Switches of the form. */
export type Gates = { fields: Record<string, Gate>; kinds: boolean; decimalQuantities: boolean };

/** Props of the product form. */
export type ProductFormProps = {
    product: ProductDetail | null;
    /** SEO panel state of the product (blank for a new one). */
    seo: SeoPanelState | null;
    labels: Record<string, string>;
    kind: string;
    storeId: string;
    stores: SelectOption[] | null;
    gates: Gates;
    languages: TabLanguage[];
    categories: ParentChoice[];
    brands: SelectOption[];
    suppliers: SelectOption[];
    taxes: SelectOption[];
    taxMode: string;
    attributeGroups: { id: string; name: string; type: string }[];
    slugSuggestions: Record<string, string[]>;
    tags: string[];
    /** Custom fields of products (definitions switched on) with their stored values. */
    customFields?: CustomFieldView[];
    baseCurrency: string | null;
    limits: {
        sku: number;
        alias: number;
        name: number;
        keyword: number;
        description: number;
        content: number;
        path: number;
    };
};

/** Data the form posts. */
export type ProductFormData = {
    kind: string;
    sku: string;
    alias: string;
    image: string;
    brand_id: string;
    supplier_id: string;
    tax_id: string;
    product_type: string;
    download_path: string;
    price: string;
    cost: string;
    stock: string;
    minimum: string;
    weight_class: string;
    weight: string;
    length_class: string;
    length: string;
    width: string;
    height: string;
    status: string;
    approve: string;
    sort: string;
    date_available: string;
    categories: string[];
    descriptions: Record<string, ProductText>;
    seo: SeoPanelValue;
    images: string[];
    variants: VariantRow[];
    build: MemberRow[];
    group: MemberRow[];
    promotion_use: string;
    promotion: { price: string; date_start: string; date_end: string };
    tags: string;
    store_id: string;
};

const EMPTY_TEXT: ProductText = { name: '', keyword: '', description: '', content: '' };

/** Starting data of the form: the stored product, or an empty one of `kind`. */
export function initialData(
    props: Pick<ProductFormProps, 'product' | 'kind' | 'languages' | 'storeId'> & { seo?: SeoPanelState | null },
): ProductFormData {
    const { product, kind, languages, storeId } = props;
    const descriptions = Object.fromEntries(
        languages.map((language) => [language.code, { ...EMPTY_TEXT, ...product?.descriptions[language.code] }]),
    );
    return {
        kind: product?.kind ?? kind,
        sku: product?.sku ?? '',
        alias: product?.alias ?? '',
        image: product?.image ?? '',
        brand_id: product?.brandId ?? '0',
        supplier_id: product?.supplierId ?? '0',
        tax_id: product?.taxId ?? 'auto',
        product_type: product?.productType ?? 'physical',
        download_path: product?.downloadPath ?? '',
        price: product?.price ?? '0',
        cost: product?.cost ?? '0',
        stock: product?.stock ?? '0',
        minimum: product?.minimum ?? '0',
        weight_class: product?.weightClass ?? '',
        weight: product?.weight ?? '0',
        length_class: product?.lengthClass ?? '',
        length: product?.length ?? '0',
        width: product?.width ?? '0',
        height: product?.height ?? '0',
        status: product?.status ?? '1',
        approve: product?.approve ?? '1',
        sort: product?.sort ?? '0',
        date_available: product?.dateAvailable ?? '',
        categories: product?.categories ?? [],
        descriptions,
        seo: seoFormValue(
            props.seo,
            languages.map((language) => language.code),
        ),
        images: product?.images ?? [],
        variants: (product?.variants ?? []).map((variant) => ({
            attribute_group_id: variant.attributeGroupId,
            name: variant.name,
            add_price: variant.addPrice,
            slug: variant.slug,
            sort: variant.sort,
        })),
        build: (product?.build ?? []).map((row) => ({
            product_id: row.productId,
            quantity: row.quantity,
            sku: row.sku,
        })),
        group: (product?.group ?? []).map((row) => ({ product_id: row.productId, quantity: '1', sku: row.sku })),
        promotion_use: product?.promotion ? '1' : '0',
        promotion: {
            price: product?.promotion?.price ?? '',
            date_start: product?.promotion?.dateStart ?? '',
            date_end: product?.promotion?.dateEnd ?? '',
        },
        tags: product?.tags ?? '',
        store_id: product ? '' : storeId,
    };
}

/** Whether `field` shows: switched on, and (for the selling fields) the product is not a group. */
export function shows(gates: Gates, field: string, kind: string): boolean {
    const selling = ['price', 'cost', 'stock', 'brand', 'supplier', 'promotion'];
    if (selling.includes(field) && kind === '2') {
        return false;
    }
    if (field === 'attribute' && kind !== '0') {
        return false;
    }
    return gates.fields[field]?.enabled ?? true;
}

/** Path of the products list, from the address of a form page. */
export function productsBase(pathname: string): string {
    return pathname.replace(/\/(create|build_create|group_create|edit\/[^/]+)$/, '');
}

/** Where the form posts: the list path to create, the edit path to save. */
export function submitUrl(pathname: string, product: ProductDetail | null): string {
    const base = productsBase(pathname);
    return product ? `${base}/edit/${product.id}` : base;
}
