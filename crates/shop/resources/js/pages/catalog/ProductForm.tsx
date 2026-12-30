/**
 * Product form (`shop::catalog/ProductForm`, US-SADM-001): create a single product, combo or group, or edit one —
 * texts per language, categories, prices with the base currency, stock, variants, members, promotion, images,
 * download and tags. Only the fields the shop configuration switches on show; the server checks and writes the same
 * set (ADR-shop-admin-product-field-gates).
 *
 * AI-DLC: unit shop-admin · story US-SADM-001
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-001
 * @aidlc-story US-SADM-product-field-config-scope
 * @aidlc-story US-SADM-money-input-currency-hint
 * @aidlc-story US-SADM-product-tag-input
 * @aidlc-story US-SADM-product-duplicate
 * @aidlc-adr ADR-shop-admin-catalog-screen-composition
 */

import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent, type ReactNode } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card, FoldCard } from '@gp247-core/components/Card';
import { CheckboxList } from '@gp247-core/components/CheckboxList';
import { ConfirmDialog } from '@gp247-core/components/ConfirmDialog';
import { CustomFields } from '@gp247-core/components/CustomFields';
import { FormField, Input, Select, Textarea, Toggle } from '@gp247-core/components/fields';
import { Icon } from '@gp247-core/components/Icon';
import { LanguageTabs, languageHasError } from '@gp247-core/components/LanguageTabs';
import { MoneyInput } from '@gp247-core/components/MoneyInput';
import { StorePicker } from '@gp247-core/components/StorePicker';
import { TagInput } from '@gp247-core/components/TagInput';
import { MediaPicker } from '@gp247-core/components/MediaPicker';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { RichEditor } from '@gp247-core/components/RichEditor';
import { useCan } from '@gp247-core/lib/can';
import { SeoPanel } from '@gp247-front/components/SeoPanel';
import { SeoTabs } from '@gp247-front/components/SeoTabs';
import { initialCustomValues, splitCustomValues, type CustomFieldValue } from '@gp247-core/lib/customField';
import { ImageList, MemberList, VariantList } from '../../catalog/product/ProductParts';
import {
    initialData,
    productsBase,
    shows,
    submitUrl,
    type ProductFormProps,
    type ProductFormData,
    type ProductText,
} from '../../catalog/product/types';
import { useLabels } from '../../catalog/labels';
import { parentOptions } from '../../catalog/tree';

const testId = (element: string) => `shop-admin-product-form-${element}`;

/** Fields of the form holding text. */
type TextKey = {
    [K in keyof ProductFormData]-?: ProductFormData[K] extends string ? K : never;
}[keyof ProductFormData];

/** Product form page. */
export default function ProductFormPage(props: ProductFormProps) {
    const { product, gates, languages, limits, baseCurrency, stores } = props;
    const t = useLabels(props.labels);
    const pathname = window.location.pathname;
    const base = productsBase(pathname);
    const canWrite = useCan('POST', base);
    const form = useForm(initialData(props));
    // WHY: before any base currency exists, money fields still say they are in the base unit (S-Cart PHP fallback).
    const currency = baseCurrency ?? t('product.base_unit_hint');
    const [duplicating, setDuplicating] = useState(false);
    const customFields = props.customFields ?? [];
    const [customValues, setCustomValues] = useState<Record<string, CustomFieldValue>>(() =>
        initialCustomValues(customFields),
    );
    const errors = form.errors as Partial<Record<string, string>>;
    const kind = form.data.kind;
    const imageStore = product?.storeId ?? (form.data.store_id || props.storeId || '');
    const awaitingStore = !product && Boolean(stores) && !form.data.store_id;
    const show = (field: string) => shows(gates, field, kind);
    const required = (field: string) => gates.fields[field]?.required ?? false;
    const setText = (code: string, field: keyof ProductText, value: string) =>
        form.setData('descriptions', {
            ...form.data.descriptions,
            [code]: { ...form.data.descriptions[code], [field]: value },
        });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        // WHY from the page, not the form: after a refusal the page comes back with the stock of that moment.
        const stockSeen = product ? initialData(props).stock : '';
        form.transform((data) => ({ ...data, stock_seen: stockSeen, ...splitCustomValues(customValues) }));
        form.post(submitUrl(pathname, product), { preserveScroll: true });
    };
    const text = (name: TextKey, label: string, options: { max?: number; numeric?: boolean; hint?: string } = {}) => (
        <FormField id={testId(name)} label={label} hint={options.hint} error={errors[name]} testId={testId(name)}>
            <Input
                id={testId(name)}
                value={form.data[name]}
                maxLength={options.max}
                inputMode={options.numeric ? 'decimal' : undefined}
                disabled={!canWrite}
                invalid={Boolean(errors[name])}
                onChange={(value) => form.setData(name, value)}
                testId={testId(name)}
            />
        </FormField>
    );
    const money = (name: 'price' | 'cost', label: string) => (
        <FormField
            id={testId(name)}
            label={`${label}${required(name) ? ' *' : ''}`}
            error={errors[name]}
            testId={testId(name)}
        >
            <MoneyInput
                id={testId(name)}
                value={form.data[name]}
                currency={currency}
                disabled={!canWrite}
                invalid={Boolean(errors[name])}
                onChange={(value) => form.setData(name, value)}
                testId={testId(name)}
            />
        </FormField>
    );
    const select = (
        name: 'brand_id' | 'supplier_id' | 'tax_id' | 'product_type',
        label: string,
        options: { value: string; label: string }[],
    ) => (
        <FormField id={testId(name)} label={label} error={errors[name]} testId={testId(name)}>
            <Select
                id={testId(name)}
                value={form.data[name]}
                options={options}
                disabled={!canWrite}
                invalid={Boolean(errors[name])}
                onChange={(value) => form.setData(name, value)}
                testId={testId(name)}
            />
        </FormField>
    );
    const section = (title: string, key: string, children: ReactNode) => (
        <Card title={title} testId={testId(key)}>
            <div className="space-y-4">{children}</div>
        </Card>
    );
    /** A section for what is seldom changed; it opens by itself when one of its `fields` is refused. */
    const folded = (title: string, key: string, fields: string[], children: ReactNode) => (
        <FoldCard
            title={title}
            openFor={
                Object.keys(errors).some((name) =>
                    fields.some((field) => name === field || name.startsWith(`${field}.`)),
                )
                    ? errors
                    : null
            }
            testId={testId(key)}
        >
            <div className="space-y-4">{children}</div>
        </FoldCard>
    );
    const titleKey = product
        ? 'action.edit'
        : kind === '1'
          ? 'admin.product.add_new_title_build'
          : kind === '2'
            ? 'admin.product.add_new_title_group'
            : 'admin.product.add_new_title';

    return (
        <AdminLayout
            titleKey="admin.menu_titles.product"
            heading={`${t(titleKey)}${product ? ` · ${product.sku}` : ''}`}
            back={{ href: base, label: t('admin.product.title'), testId: testId('back') }}
            actions={
                product && canWrite ? (
                    <Button
                        variant="secondary"
                        onClick={() => setDuplicating(true)}
                        testId="admin-product-form-duplicate"
                    >
                        <Icon name="copy" className="size-4" />
                        {t('admin.product.duplicate')}
                    </Button>
                ) : null
            }
        >
            <form onSubmit={submit} noValidate className="space-y-4" data-testid={testId('form')}>
                {!product && stores ? (
                    <StorePicker
                        label={t('admin.catalog.choose_store')}
                        stores={stores}
                        value={form.data.store_id}
                        error={errors.store_id}
                        onChange={(value) => router.visit(`${pathname}?store=${encodeURIComponent(value)}`)}
                        testId={testId('store')}
                    />
                ) : null}
                {errors.store_id && !stores ? (
                    <p
                        role="alert"
                        className="text-sm text-red-600 dark:text-red-400"
                        data-testid={testId('store-error')}
                    >
                        {errors.store_id}
                    </p>
                ) : null}
                <SeoTabs
                    errors={errors}
                    testId="shop-admin-product-form"
                    className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1fr)_21rem]"
                    seo={
                        <Card testId={testId('seo')}>
                            <SeoPanel
                                value={form.data.seo}
                                onChange={(next) => form.setData('seo', next)}
                                languages={languages}
                                urls={props.seo?.urls}
                                errors={errors}
                                own={(code) => ({
                                    title: form.data.descriptions[code]?.name ?? '',
                                    description: form.data.descriptions[code]?.description ?? '',
                                })}
                                disabled={!canWrite}
                            />
                        </Card>
                    }
                >
                    <div className="min-w-0 space-y-4">
                        {section(
                            t('admin.product.main'),
                            'pricing',
                            <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                                {text('sku', t('product.sku'), { max: limits.sku })}
                                {kind !== '2' ? (
                                    <>
                                        {show('price') ? money('price', t('product.price')) : null}
                                        {show('cost') ? money('cost', t('product.cost')) : null}
                                        {select('tax_id', t('product.tax'), [
                                            { value: 'auto', label: t('admin.catalog.tax_auto') },
                                            { value: '0', label: t('admin.catalog.tax_none') },
                                            ...props.taxes,
                                        ])}
                                        {show('stock')
                                            ? text('stock', `${t('product.stock')}${required('stock') ? ' *' : ''}`, {
                                                  numeric: true,
                                              })
                                            : null}
                                        {product ? (
                                            <p
                                                className="sm:col-span-2 xl:col-span-3 text-sm text-gray-600 dark:text-gray-300"
                                                data-testid={testId('sold')}
                                            >{`${t('product.sold')}: ${product.sold}`}</p>
                                        ) : null}
                                    </>
                                ) : null}
                            </div>,
                        )}
                        {section(
                            t('product.image'),
                            'images-section',
                            <>
                                <MediaPicker
                                    category="product"
                                    store={imageStore}
                                    awaitingStore={awaitingStore}
                                    hint={t('admin.catalog.image_hint')}
                                    id={testId('image-input')}
                                    label={t('product.image')}
                                    value={form.data.image}
                                    error={errors.image}
                                    maxLength={limits.path}
                                    disabled={!canWrite}
                                    onChange={(value) => form.setData('image', value)}
                                    testId={testId('image')}
                                />
                                <ImageList
                                    store={imageStore}
                                    awaitingStore={awaitingStore}
                                    label={t}
                                    images={form.data.images}
                                    errors={errors}
                                    maxLength={limits.path}
                                    disabled={!canWrite}
                                    onChange={(images) => form.setData('images', images)}
                                />
                            </>,
                        )}
                        {section(
                            t('admin.product.texts'),
                            'texts',
                            <LanguageTabs
                                languages={languages}
                                hasError={(code) => languageHasError(errors, 'descriptions', code)}
                                testId={testId('languages')}
                            >
                                {(code) => {
                                    const at = (field: string) => `descriptions.${code}.${field}`;
                                    const value = form.data.descriptions[code] ?? {
                                        name: '',
                                        keyword: '',
                                        description: '',
                                        content: '',
                                    };
                                    return (
                                        <>
                                            {(['name', 'keyword'] as const).map((field) => (
                                                <FormField
                                                    key={field}
                                                    id={testId(`${code}-${field}`)}
                                                    label={t(`product.${field}`)}
                                                    error={errors[at(field)]}
                                                    testId={testId(`${code}-${field}`)}
                                                >
                                                    <Input
                                                        id={testId(`${code}-${field}`)}
                                                        value={value[field]}
                                                        maxLength={limits[field]}
                                                        disabled={!canWrite}
                                                        invalid={Boolean(errors[at(field)])}
                                                        onChange={(next) => setText(code, field, next)}
                                                        testId={testId(`${code}-${field}`)}
                                                    />
                                                </FormField>
                                            ))}
                                            <FormField
                                                id={testId(`${code}-description`)}
                                                label={t('product.description')}
                                                error={errors[at('description')]}
                                                testId={testId(`${code}-description`)}
                                            >
                                                <Textarea
                                                    id={testId(`${code}-description`)}
                                                    value={value.description}
                                                    maxLength={limits.description}
                                                    disabled={!canWrite}
                                                    invalid={Boolean(errors[at('description')])}
                                                    onChange={(next) => setText(code, 'description', next)}
                                                    testId={testId(`${code}-description`)}
                                                />
                                            </FormField>
                                            {kind !== '2' ? (
                                                <RichEditor
                                                    key={code}
                                                    id={testId(`${code}-content`)}
                                                    label={t('product.content')}
                                                    value={value.content}
                                                    error={errors[at('content')]}
                                                    maxLength={limits.content}
                                                    disabled={!canWrite}
                                                    category="product"
                                                    store={imageStore}
                                                    awaitingStore={awaitingStore}
                                                    onChange={(next) => setText(code, 'content', next)}
                                                    testId={testId(`${code}-content`)}
                                                />
                                            ) : null}
                                        </>
                                    );
                                }}
                            </LanguageTabs>,
                        )}
                        {show('attribute')
                            ? section(
                                  t('product.attribute'),
                                  'variants-section',
                                  <VariantList
                                      rows={form.data.variants}
                                      groups={props.attributeGroups}
                                      suggestions={props.slugSuggestions}
                                      currency={currency}
                                      errors={errors}
                                      disabled={!canWrite}
                                      onChange={(rows) => form.setData('variants', rows)}
                                  />,
                              )
                            : null}
                        {kind === '1' || kind === '2'
                            ? section(
                                  t(kind === '1' ? 'product.build' : 'product.group'),
                                  'members-section',
                                  <MemberList
                                      field={kind === '1' ? 'build' : 'group'}
                                      rows={kind === '1' ? form.data.build : form.data.group}
                                      searchUrl={`${base}/search`}
                                      store={product?.storeId ?? props.storeId}
                                      except={product?.id ?? null}
                                      withQuantity={kind === '1'}
                                      errors={errors}
                                      disabled={!canWrite}
                                      onChange={(rows) => form.setData(kind === '1' ? 'build' : 'group', rows)}
                                  />,
                              )
                            : null}
                    </div>
                    <div className="min-w-0 space-y-4">
                        {section(
                            t('admin.product.on_sale'),
                            'identity',
                            <>
                                {(['status', 'approve'] as const).map((name) => (
                                    <div key={name} className="flex items-center gap-3">
                                        <Toggle
                                            id={testId(name)}
                                            checked={form.data[name] === '1'}
                                            label={t(`product.${name}`)}
                                            disabled={!canWrite}
                                            onChange={(on) => form.setData(name, on ? '1' : '0')}
                                            testId={testId(name)}
                                        />
                                        <span className="text-sm">{t(`product.${name}`)}</span>
                                    </div>
                                ))}
                                <div data-testid={testId('categories-field')}>
                                    <CheckboxList
                                        label={t('product.category')}
                                        choices={parentOptions(props.categories, null).map((option) => ({
                                            id: option.value,
                                            label: option.label,
                                        }))}
                                        selected={form.data.categories}
                                        onChange={(ids) => form.setData('categories', ids)}
                                        filterPlaceholder={t('admin.catalog.filter')}
                                        emptyLabel={t('admin.no_records')}
                                        error={errors.categories}
                                        disabled={!canWrite}
                                        testId={testId('categories-list')}
                                    />
                                </div>
                                {kind !== '2' ? (
                                    <>
                                        {show('brand')
                                            ? select('brand_id', t('product.brand'), [
                                                  { value: '0', label: '—' },
                                                  ...props.brands,
                                              ])
                                            : null}
                                        {show('supplier')
                                            ? select('supplier_id', t('product.supplier'), [
                                                  { value: '0', label: '—' },
                                                  ...props.suppliers,
                                              ])
                                            : null}
                                    </>
                                ) : null}
                            </>,
                        )}
                        {show('promotion')
                            ? section(
                                  t('product.promotion'),
                                  'promotion',
                                  <>
                                      <div className="flex items-center gap-3">
                                          <Toggle
                                              id={testId('promotion-use')}
                                              checked={form.data.promotion_use === '1'}
                                              label={t('admin.product.promotion_use')}
                                              disabled={!canWrite}
                                              onChange={(on) => form.setData('promotion_use', on ? '1' : '0')}
                                              testId={testId('promotion-use')}
                                          />
                                          <span className="text-sm">{t('admin.product.promotion_use')}</span>
                                      </div>
                                      {form.data.promotion_use === '1' ? (
                                          <>
                                              <FormField
                                                  id={testId('promotion-price')}
                                                  label={t('product.price_promotion')}
                                                  error={errors['promotion.price']}
                                                  testId={testId('promotion-price')}
                                              >
                                                  <MoneyInput
                                                      id={testId('promotion-price')}
                                                      value={form.data.promotion.price}
                                                      currency={currency}
                                                      disabled={!canWrite}
                                                      invalid={Boolean(errors['promotion.price'])}
                                                      onChange={(value) =>
                                                          form.setData('promotion', {
                                                              ...form.data.promotion,
                                                              price: value,
                                                          })
                                                      }
                                                      testId={testId('promotion-price')}
                                                  />
                                              </FormField>
                                              {(['date_start', 'date_end'] as const).map((name) => (
                                                  <FormField
                                                      key={name}
                                                      id={testId(`promotion-${name}`)}
                                                      label={t(
                                                          name === 'date_start'
                                                              ? 'product.price_promotion_start'
                                                              : 'product.price_promotion_end',
                                                      )}
                                                      error={errors[`promotion.${name}`]}
                                                      testId={testId(`promotion-${name}`)}
                                                  >
                                                      <Input
                                                          id={testId(`promotion-${name}`)}
                                                          type="datetime-local"
                                                          value={form.data.promotion[name]}
                                                          disabled={!canWrite}
                                                          invalid={Boolean(errors[`promotion.${name}`])}
                                                          onChange={(value) =>
                                                              form.setData('promotion', {
                                                                  ...form.data.promotion,
                                                                  [name]: value,
                                                              })
                                                          }
                                                          testId={testId(`promotion-${name}`)}
                                                      />
                                                  </FormField>
                                              ))}
                                          </>
                                      ) : null}
                                  </>,
                              )
                            : null}
                        {folded(
                            t('admin.product.delivery'),
                            'delivery',
                            [
                                'product_type',
                                'download_path',
                                'weight_class',
                                'weight',
                                'length_class',
                                'length',
                                'width',
                                'height',
                                'date_available',
                            ],
                            <>
                                {show('productType')
                                    ? select('product_type', t('product.tag'), [
                                          { value: 'physical', label: t('product.tag_physical') },
                                          { value: 'download', label: t('product.tag_download') },
                                      ])
                                    : null}
                                {show('productType') && form.data.product_type === 'download'
                                    ? text('download_path', t('product.download_path'), { max: limits.path })
                                    : null}
                                {show('weight') ? (
                                    <>
                                        {text('weight_class', t('product.weight_class'))}
                                        {text('weight', t('product.weight'), { numeric: true })}
                                    </>
                                ) : null}
                                {show('length') ? (
                                    <>
                                        {text('length_class', t('product.length_class'))}
                                        {text('length', t('product.length'), { numeric: true })}
                                        {text('width', t('product.width'), { numeric: true })}
                                        {text('height', t('product.height'), { numeric: true })}
                                    </>
                                ) : null}
                                {show('available') ? (
                                    <FormField
                                        id={testId('date_available')}
                                        label={t('product.date_available')}
                                        error={errors.date_available}
                                        testId={testId('date_available')}
                                    >
                                        <Input
                                            id={testId('date_available')}
                                            type="date"
                                            value={form.data.date_available}
                                            disabled={!canWrite}
                                            invalid={Boolean(errors.date_available)}
                                            onChange={(value) => form.setData('date_available', value)}
                                            testId={testId('date_available')}
                                        />
                                    </FormField>
                                ) : null}
                            </>,
                        )}
                        {show('tags')
                            ? section(
                                  t('product.tags'),
                                  'tags-section',
                                  <FormField
                                      id="product-tags"
                                      label={t('product.tags')}
                                      hint={t('product.tags_help')}
                                      error={errors.tags}
                                      testId="shop-admin-product-tags-field"
                                  >
                                      <TagInput
                                          id="product-tags"
                                          value={form.data.tags}
                                          suggestions={props.tags}
                                          placeholder={t('product.tags_placeholder')}
                                          disabled={!canWrite}
                                          invalid={Boolean(errors.tags)}
                                          onChange={(value) => form.setData('tags', value)}
                                          testId="shop-admin-product-tags-input"
                                      />
                                  </FormField>,
                              )
                            : null}
                        {customFields.length > 0
                            ? section(
                                  t('admin.custom_field.section'),
                                  'custom-fields-section',
                                  <CustomFields
                                      fields={customFields}
                                      values={customValues}
                                      errors={errors}
                                      disabled={!canWrite}
                                      onChange={(code, value) =>
                                          setCustomValues((values) => ({ ...values, [code]: value }))
                                      }
                                      testId="shop-admin-product-custom-fields"
                                  />,
                              )
                            : null}
                        {folded(
                            t('admin.product.more'),
                            'more',
                            ['alias', 'sort', 'minimum'],
                            <>
                                {text('alias', t('admin.catalog.alias'), {
                                    max: limits.alias,
                                    hint: t('admin.category.alias_validate'),
                                })}
                                {kind !== '2' ? text('minimum', t('product.minimum'), { numeric: true }) : null}
                                {text('sort', t('product.sort'), { numeric: true })}
                            </>,
                        )}
                    </div>
                </SeoTabs>
                {canWrite ? (
                    <div className="sticky bottom-0 z-10 -mx-4 flex justify-end border-t border-gray-200 bg-white px-4 py-3 sm:mx-0 sm:rounded-t-lg sm:border-x dark:border-gray-700 dark:bg-gray-800">
                        <Button type="submit" busy={form.processing} testId={testId('submit')}>
                            {t('action.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
            {product ? (
                <ConfirmDialog
                    open={duplicating}
                    message={t('admin.product.duplicate_confirm')}
                    confirmLabel={t('admin.product.duplicate')}
                    cancelLabel={t('action.confirm_cancel')}
                    busy={false}
                    onConfirm={() =>
                        router.post(`${base}/duplicate/${product.id}`, {}, { onFinish: () => setDuplicating(false) })
                    }
                    onCancel={() => setDuplicating(false)}
                    testId={testId('duplicate-dialog')}
                />
            ) : null}
        </AdminLayout>
    );
}
