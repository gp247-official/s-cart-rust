/**
 * "Website information" (`core::store/WebsiteInfo`): images, contact details, language, domain, currency, template
 * and the texts of every language of the administrator's store, saved together with the Save button, and the
 * maintenance switch, saved at once. A new domain or template is asked about before anything is sent.
 *
 * AI-DLC: unit admin-shell · story US-UI-009
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-009
 * @aidlc-story US-DEP-005
 * @aidlc-story US-UI-004
 * @aidlc-adr ADR-admin-shell-website-info-screen
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent, type KeyboardEvent } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { describedBy, FormField, Input, Select, Textarea, Toggle, type SelectOption } from '../../components/fields';
import { languageHasError, LanguageTabs, type TabLanguage } from '../../components/LanguageTabs';
import { MediaPicker } from '../../components/MediaPicker';
import { RichEditor } from '../../components/RichEditor';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { storeOfFolder } from '../../lib/media';
import {
    changesToConfirm,
    initialForm,
    payload,
    withoutRiskyChanges,
    withText,
    type StoreInfo,
    type StoreInfoForm,
    type StoreTexts,
} from '../../lib/storeInfo';
import { adminUrl, type AdminSharedProps, type FieldErrors } from '../../lib/types';

type WebsiteInfoProps = {
    info: StoreInfo;
    languages: TabLanguage[];
    /** `null` when the shop is not installed. */
    currencies: SelectOption[] | null;
    /** `null` when the storefront is not installed. */
    templates: SelectOption[] | null;
    canEditDomain: boolean;
    imageFolder: string;
    limits: Record<string, number>;
};

/** Text and choice fields of the form, apart from the texts per language. */
type FieldKey = Exclude<keyof StoreInfoForm, 'descriptions'>;

const IMAGES: [FieldKey, string][] = [
    ['logo', 'store.logo'],
    ['icon', 'store.icon'],
    ['og_image', 'store.og_image'],
];
const CONTACTS: [FieldKey, string][] = [
    ['phone', 'store.phone'],
    ['long_phone', 'store.long_phone'],
    ['email', 'store.email'],
    ['time_active', 'store.time_active'],
    ['address', 'store.address'],
    ['office', 'store.office'],
    ['warehouse', 'store.warehouse'],
];

const testId = (element: string) => `admin-shell-website-info-${element}`;

/** The screen. */
export default function WebsiteInfoPage(props: WebsiteInfoProps) {
    const { info, languages, currencies, templates, canEditDomain, imageFolder, limits } = props;
    const t = useT();
    const page = usePage<AdminSharedProps>();
    const url = adminUrl('/store_info', page.props.app.adminPrefix);
    const canWrite = useCan('POST', url);
    const form = useForm<StoreInfoForm>(initialForm(info));
    // WHY the form's own errors: the page's are replaced when the maintenance switch answers.
    const errors = form.errors as FieldErrors;
    const [confirming, setConfirming] = useState(false);
    const templateLabel = (value: string) => templates?.find((choice) => choice.value === value)?.label ?? value;
    const changes = changesToConfirm(form.data, info, templateLabel);

    const save = () => {
        form.transform((data) => payload(data, info));
        form.post(url, {
            preserveScroll: true,
            // WHY: the server trims texts and rewrites the domain; the form must continue from what it stored.
            onSuccess: (next) => {
                const stored = initialForm((next.props as unknown as WebsiteInfoProps).info);
                form.setDefaults(stored);
                form.setData(stored);
            },
            onFinish: () => setConfirming(false),
        });
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (changes.length > 0) {
            setConfirming(true);
        } else {
            save();
        }
    };
    const set = (key: FieldKey, value: string) => form.setData((data) => ({ ...data, [key]: value }));
    // WHY: people writing with an input method (Japanese, Vietnamese) press Enter to finish a word; only the Save
    // button may save the store.
    const keepEnterFromSaving = (event: KeyboardEvent) => {
        if (event.key === 'Enter' && event.target instanceof HTMLInputElement) {
            event.preventDefault();
        }
    };

    const text = (key: FieldKey, labelKey: string, hint: string | null = null) => (
        <TextRow
            key={key}
            id={testId(key)}
            label={t(labelKey)}
            hint={hint}
            value={form.data[key]}
            error={errors[key]}
            maxLength={limits[key]}
            multiline={key === 'time_active'}
            disabled={!canWrite}
            onChange={(value) => set(key, value)}
        />
    );
    const choice = (key: FieldKey, labelKey: string, options: SelectOption[]) => (
        <FormField id={testId(key)} label={t(labelKey)} error={errors[key]} testId={testId(key)}>
            <Select
                id={testId(key)}
                value={form.data[key]}
                options={options}
                disabled={!canWrite}
                invalid={Boolean(errors[key])}
                describedById={describedBy(testId(key), null, errors[key])}
                onChange={(value) => set(key, value)}
                testId={testId(key)}
            />
        </FormField>
    );

    return (
        <AdminLayout titleKey="admin.store.title">
            <MaintenanceSwitch active={info.active} url={`${url}/active`} disabled={!canWrite} />
            <form onSubmit={submit} onKeyDown={keepEnterFromSaving} noValidate className="space-y-6">
                <div className="grid grid-cols-1 gap-6 xl:grid-cols-2">
                    <Card title={t('admin.store.config_info')} testId={testId('details')}>
                        <div className="space-y-4">
                            {IMAGES.map(([key, labelKey]) => (
                                <MediaPicker
                                    key={key}
                                    id={testId(key)}
                                    label={t(labelKey)}
                                    value={form.data[key]}
                                    category="logo"
                                    store={storeOfFolder(imageFolder)}
                                    hint={t('admin.store.image_hint', { folder: imageFolder })}
                                    placeholder={`${imageFolder}/`}
                                    error={errors[key]}
                                    maxLength={limits[key]}
                                    wholePreview
                                    disabled={!canWrite}
                                    onChange={(value) => set(key, value)}
                                    testId={testId(key)}
                                />
                            ))}
                            {CONTACTS.map(([key, labelKey]) => text(key, labelKey))}
                            {choice('language', 'store.language', languageOptions(languages, info.language))}
                            {canEditDomain ? text('domain', 'admin.store.domain', t('admin.store.domain_hint')) : null}
                            {currencies ? choice('currency', 'store.currency', currencies) : null}
                            {templates ? choice('template', 'admin.store.template', templates) : null}
                        </div>
                    </Card>
                    <Card testId={testId('texts')}>
                        <LanguageTabs
                            languages={languages}
                            hasError={(code) => languageHasError(errors, 'descriptions', code)}
                            testId={testId('languages')}
                        >
                            {(code) => (
                                <LanguageTexts
                                    code={code}
                                    texts={form.data.descriptions[code]}
                                    errors={errors}
                                    limits={limits}
                                    disabled={!canWrite}
                                    store={storeOfFolder(imageFolder)}
                                    onChange={(field, value) =>
                                        form.setData((data) => withText(data, code, field, value))
                                    }
                                />
                            )}
                        </LanguageTabs>
                    </Card>
                </div>
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={form.processing} testId={testId('submit')}>
                            {t('admin.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
            <ConfirmDialog
                open={confirming}
                message={changes.map((change) => t(change.messageKey, change.params)).join(' ')}
                confirmLabel={t('admin.store.template_switch_confirm')}
                cancelLabel={t('action.confirm_cancel')}
                busy={form.processing}
                onConfirm={() => {
                    if (!form.processing) {
                        save();
                    }
                }}
                onCancel={() => {
                    form.setData((data) => withoutRiskyChanges(data, info));
                    setConfirming(false);
                }}
                testId={testId('confirm')}
            />
        </AdminLayout>
    );
}

/** Active languages, plus the stored one when it was switched off since. */
function languageOptions(languages: TabLanguage[], stored: string): SelectOption[] {
    const options = languages.map(({ code, name }) => ({ value: code, label: name }));
    return options.some(({ value }) => value === stored) ? options : [{ value: stored, label: stored }, ...options];
}

type TextRowProps = {
    id: string;
    label: string;
    hint?: string | null;
    value: string;
    error?: string;
    maxLength?: number;
    multiline?: boolean;
    rows?: number;
    disabled: boolean;
    onChange: (value: string) => void;
};

/** A labelled text, on one line or several. */
function TextRow({ id, label, hint = null, value, error, multiline, rows = 2, onChange, ...rest }: TextRowProps) {
    const control = {
        id,
        value,
        invalid: Boolean(error),
        describedById: describedBy(id, hint, error),
        onChange,
        testId: id,
        ...rest,
    };
    return (
        <FormField id={id} label={label} hint={hint} error={error} testId={id}>
            {multiline ? <Textarea rows={rows} {...control} /> : <Input {...control} />}
        </FormField>
    );
}

type LanguageTextsProps = {
    code: string;
    texts: StoreTexts | undefined;
    errors: FieldErrors;
    limits: Record<string, number>;
    disabled: boolean;
    /** Store whose pictures the texts use. */
    store: string;
    onChange: (field: keyof StoreTexts, value: string) => void;
};

/** Texts of one language, the maintenance page last. */
function LanguageTexts({ code, texts, errors, limits, disabled, store, onChange }: LanguageTextsProps) {
    const t = useT();
    if (!texts) {
        return null;
    }
    const row = (
        field: keyof StoreTexts,
        labelKey: string,
        options: { hint?: string; multiline?: boolean; rows?: number } = {},
    ) => (
        <TextRow
            id={testId(`${code}-${field.replace('_', '-')}`)}
            label={t(labelKey)}
            value={texts[field]}
            error={errors[`descriptions.${code}.${field}`]}
            maxLength={limits[field]}
            disabled={disabled}
            onChange={(value) => onChange(field, value)}
            {...options}
        />
    );
    return (
        <>
            {row('name', 'store.title')}
            {row('keyword', 'store.keyword')}
            {row('description', 'store.description', { multiline: true, rows: 4 })}
            <h3 className="border-t border-gray-200 pt-4 text-sm font-semibold text-gray-700 dark:border-gray-700 dark:text-gray-200">
                {t('admin.maintain.title')}
            </h3>
            <RichEditor
                key={code}
                id={testId(`${code}-maintain-content`)}
                label={t('admin.maintain.content')}
                hint={t('admin.store.maintain_content_hint')}
                value={texts.maintain_content}
                error={errors[`descriptions.${code}.maintain_content`]}
                maxLength={limits.maintain_content}
                disabled={disabled}
                category="content"
                store={store}
                onChange={(value) => onChange('maintain_content', value)}
                testId={testId(`${code}-maintain-content`)}
            />
            {row('maintain_note', 'admin.maintain.description_note', { hint: t('admin.store.maintain_note_hint') })}
        </>
    );
}

/** Opens the store to customers or closes it; saved as soon as it moves. */
function MaintenanceSwitch({ active, url, disabled }: { active: boolean; url: string; disabled: boolean }) {
    const t = useT();
    const [busy, setBusy] = useState(false);
    const move = (next: boolean) =>
        router.post(
            url,
            { active: next },
            {
                preserveScroll: true,
                // WHY: the form beside the switch may hold edits not saved yet; they must survive the page refresh.
                preserveState: true,
                onStart: () => setBusy(true),
                onFinish: () => setBusy(false),
            },
        );
    return (
        <Card testId={testId('state')}>
            <div className="flex flex-wrap items-center gap-3">
                <span className="text-sm font-medium text-gray-700 dark:text-gray-200">{t('admin.store.state')}</span>
                <Toggle
                    id={testId('active')}
                    checked={active}
                    label={t('admin.store.state_live')}
                    disabled={disabled || busy}
                    describedById={testId('active-hint')}
                    onChange={move}
                    testId={testId('active')}
                />
                <span
                    className={`rounded-full px-2 py-0.5 text-xs font-semibold ${active ? 'bg-green-100 text-green-800' : 'bg-amber-100 text-amber-800'}`}
                    data-testid={testId('active-label')}
                >
                    {t(active ? 'admin.store.state_live' : 'admin.store.state_maintenance')}
                </span>
            </div>
            <p id={testId('active-hint')} className="mt-2 text-xs text-gray-500 dark:text-gray-400">
                {t('admin.store.state_hint')}
            </p>
        </Card>
    );
}
