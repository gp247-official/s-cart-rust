/**
 * Configuration form (`core::config/Form`): any form a crate registered, in titled blocks, inside the hub's tabs.
 * Secrets are write-only: the page only knows whether one is set, a blank field keeps it and removing it asks
 * first. The mail settings are saved only with the administrator's own password.
 *
 * AI-DLC: unit admin-shell · story US-UI-005
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-005
 * @aidlc-story US-UI-008
 * @aidlc-story US-AUI-config-form-sections
 * @aidlc-story US-AUI-config-form-secret-write-only
 * @aidlc-story US-admin-shell-locked-config-effective-state
 * @aidlc-story US-admin-shell-config-hub-tab-registry
 * @aidlc-story US-admin-shell-mail-test-send
 * @aidlc-story US-admin-shell-mail-delivery-warning
 * @aidlc-story US-admin-shell-config-form-readiness
 */

import { router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Button } from '../../components/Button';
import { Card } from '../../components/Card';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { describedBy, FormField, Input, Select, Textarea, Toggle } from '../../components/fields';
import { OwnPasswordField } from '../../components/OwnPasswordField';
import { Tabs, type TabLink } from '../../components/Tabs';
import { ReadinessCard } from '../../components/ReadinessList';
import AdminLayout from '../../layouts/AdminLayout';
import { useCan } from '../../lib/can';
import { parseChecklist, serializeChecklist, toggleChoice } from '../../lib/checklist';
import { useT } from '../../lib/i18n';
import type { ReadinessItem } from '../../lib/readiness';
import type { AdminSharedProps, FieldErrors } from '../../lib/types';
import MailPanel, { type MailPanelProps } from './MailPanel';

/** A field as the server describes it. */
export type ConfigFieldView = {
    key: string;
    label: string;
    hint: string | null;
    kind: 'text' | 'textarea' | 'email' | 'number' | 'bool' | 'select' | 'secret' | 'checklist';
    maxLength: number | null;
    min: number | null;
    max: number | null;
    options: { value: string; label: string }[];
    value: string | null;
    secretSet: boolean | null;
    global: boolean;
    readOnly: boolean;
    /** Whether a layered setting shows the GLOBAL base because this store has no value of its own. */
    inherited: boolean;
    locked: { reason: string; url: string | null } | null;
};

export type SectionView = { id: string; title: string; hint: string | null; fields: ConfigFieldView[] };
export type SecretLabels = { saved: string; notSet: string; clear: string; clearConfirm: string; keep: string };

type FormPageProps = {
    form: { key: string; title: string; sections: SectionView[] };
    tabs: TabLink[];
    active: string;
    secretLabels: SecretLabels;
    globalHint: string;
    /** What the form still needs for the store being edited. */
    readiness?: ReadinessItem[];
    /** Warnings and test mail of the Email & SMTP tab (absent on other forms). */
    mail?: MailPanelProps | null;
};

type FormData = { values: Record<string, string>; clear: string[]; current_password: string };

/** Values the form starts from: the values in force, blank for secrets. */
export function initialValues(sections: SectionView[]): Record<string, string> {
    const values: Record<string, string> = {};
    for (const field of sections.flatMap((section) => section.fields)) {
        values[field.key] = field.kind === 'secret' ? '' : (field.value ?? '');
    }
    return values;
}

/** Keys of the secret fields, blanked again once the server has them. */
function secretKeys(sections: SectionView[]): string[] {
    return sections
        .flatMap((section) => section.fields)
        .filter((field) => field.kind === 'secret')
        .map((field) => field.key);
}

/** Configuration form page. */
export default function ConfigFormPage({
    form,
    tabs,
    active,
    secretLabels,
    globalHint,
    readiness,
    mail,
}: FormPageProps) {
    const t = useT();
    const page = usePage<AdminSharedProps & { errors: FieldErrors }>();
    const data = useForm<FormData>({ values: initialValues(form.sections), clear: [], current_password: '' });
    const [clearing, setClearing] = useState<string | null>(null);
    const [clearBusy, setClearBusy] = useState(false);
    const testId = (element: string) => `admin-shell-config-form-${element}`;
    const errors = page.props.errors ?? {};
    const url = tabs.find((tab) => tab.key === active)?.url ?? window.location.pathname;
    const canWrite = useCan('POST', url);

    const setValue = (key: string, value: string) => data.setData('values', { ...data.data.values, [key]: value });
    // WHY: a saved secret must not stay typed in the page, where it could be read back or posted again.
    const blankSecrets = (keys: string[]) =>
        data.setData((current) => ({
            ...current,
            values: { ...current.values, ...Object.fromEntries(keys.map((key) => [key, ''])) },
            current_password: '',
        }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        data.post(url, {
            preserveScroll: true,
            onSuccess: () => blankSecrets(secretKeys(form.sections)),
            onError: () => data.setData((current) => ({ ...current, current_password: '' })),
        });
    };
    // WHY: removing a secret posts only that removal, so unsaved edits elsewhere in the form are not saved with it.
    const clearSecret = (key: string) =>
        router.post(
            url,
            { values: {}, clear: [key], current_password: data.data.current_password },
            {
                preserveScroll: true,
                onStart: () => setClearBusy(true),
                onSuccess: () => blankSecrets([key]),
                onFinish: () => {
                    setClearBusy(false);
                    setClearing(null);
                },
            },
        );

    return (
        <AdminLayout titleKey="admin.cfg_title" heading={tabs.length === 0 ? form.title : undefined}>
            <Tabs tabs={tabs} active={active} testId="admin-shell-config-tab" />
            <ReadinessCard checks={readiness ?? []} testId={testId('readiness')} />
            <form onSubmit={submit} noValidate className="space-y-6" data-testid={testId(form.key)}>
                {form.sections.map((section) => (
                    <Card
                        key={section.id}
                        title={section.title}
                        hint={section.hint}
                        testId={testId(`section-${section.id}`)}
                    >
                        <div className="grid gap-4 md:grid-cols-2">
                            {section.fields.map((field) => (
                                <ConfigInput
                                    key={field.key}
                                    field={canWrite ? field : { ...field, readOnly: true }}
                                    value={data.data.values[field.key] ?? ''}
                                    error={errors[`values.${field.key}`]}
                                    secretLabels={secretLabels}
                                    globalHint={globalHint}
                                    onChange={(value) => setValue(field.key, value)}
                                    onClear={() => setClearing(field.key)}
                                    testId={testId(field.key)}
                                />
                            ))}
                        </div>
                    </Card>
                ))}
                {canWrite && mail ? (
                    <OwnPasswordField
                        id="config"
                        value={data.data.current_password}
                        hint={t('admin.own_password.mail_hint')}
                        error={errors.current_password}
                        testId={testId('own-password')}
                        onChange={(value) => data.setData((current) => ({ ...current, current_password: value }))}
                    />
                ) : null}
                {canWrite ? (
                    <div className="flex justify-end">
                        <Button type="submit" busy={data.processing} testId={testId('submit')}>
                            {t('action.save')}
                        </Button>
                    </div>
                ) : null}
            </form>
            {mail ? (
                <div className="mt-6">
                    <MailPanel panel={mail} dirty={data.isDirty} canWrite={canWrite} />
                </div>
            ) : null}
            <ConfirmDialog
                open={clearing !== null}
                message={secretLabels.clearConfirm}
                confirmLabel={secretLabels.clear}
                cancelLabel={t('action.confirm_cancel')}
                busy={clearBusy}
                onConfirm={() => clearing && !clearBusy && clearSecret(clearing)}
                onCancel={() => setClearing(null)}
                testId={testId('clear-dialog')}
            />
        </AdminLayout>
    );
}

export type ConfigInputProps = {
    field: ConfigFieldView;
    value: string;
    error?: string;
    secretLabels: SecretLabels;
    globalHint: string;
    /** Line shown under a layered setting this store still inherits. */
    inheritedHint?: string;
    onChange: (value: string) => void;
    onClear: () => void;
    testId: string;
};

/** The control of one field, by kind; a locked or read-only field shows its value without an input. */
export function ConfigInput(props: ConfigInputProps) {
    const { field, value, error, secretLabels, globalHint, inheritedHint, onChange, onClear, testId } = props;
    const id = `config-${field.key}`;
    const hint =
        [field.hint, field.global ? globalHint : null, field.inherited ? (inheritedHint ?? null) : null]
            .filter(Boolean)
            .join(' ') || null;
    const described = describedBy(id, hint, error);
    const disabled = field.locked !== null || field.readOnly;
    const control = (() => {
        switch (field.kind) {
            case 'bool':
                return (
                    <Toggle
                        id={id}
                        checked={value === '1'}
                        label={field.label}
                        disabled={disabled}
                        describedById={described}
                        onChange={(checked) => onChange(checked ? '1' : '0')}
                        testId={testId}
                    />
                );
            case 'select':
                return (
                    <Select
                        id={id}
                        value={value}
                        options={field.options}
                        disabled={disabled}
                        invalid={Boolean(error)}
                        describedById={described}
                        onChange={onChange}
                        testId={testId}
                    />
                );
            case 'checklist': {
                const chosen = parseChecklist(value);
                return (
                    <div
                        className="flex flex-wrap gap-4"
                        role="group"
                        aria-describedby={described}
                        data-testid={testId}
                    >
                        {field.options.map((option) => (
                            <label key={option.value} className="flex items-center gap-2 text-sm">
                                <input
                                    type="checkbox"
                                    checked={chosen.includes(option.value)}
                                    disabled={disabled}
                                    onChange={() =>
                                        onChange(serializeChecklist(field.options, toggleChoice(chosen, option.value)))
                                    }
                                    data-testid={`${testId}-${option.value}`}
                                />
                                {option.label}
                            </label>
                        ))}
                    </div>
                );
            }
            case 'textarea':
                return (
                    <Textarea
                        id={id}
                        value={value}
                        maxLength={field.maxLength ?? undefined}
                        disabled={disabled}
                        invalid={Boolean(error)}
                        describedById={described}
                        onChange={onChange}
                        testId={testId}
                    />
                );
            case 'secret':
                return (
                    <div className="space-y-2">
                        <Input
                            id={id}
                            type="password"
                            autoComplete="new-password"
                            value={value}
                            placeholder={field.secretSet ? secretLabels.keep : ''}
                            disabled={disabled}
                            invalid={Boolean(error)}
                            describedById={described}
                            onChange={onChange}
                            testId={testId}
                        />
                        <div className="flex items-center gap-3 text-xs">
                            <span data-testid={`${testId}-state`}>
                                {field.secretSet ? secretLabels.saved : secretLabels.notSet}
                            </span>
                            {field.secretSet && !disabled ? (
                                <Button variant="ghost" onClick={onClear} testId={`${testId}-clear`}>
                                    {secretLabels.clear}
                                </Button>
                            ) : null}
                        </div>
                    </div>
                );
            default:
                return (
                    <Input
                        id={id}
                        type={field.kind === 'number' ? 'number' : field.kind === 'email' ? 'email' : 'text'}
                        value={value}
                        min={field.min ?? undefined}
                        max={field.max ?? undefined}
                        maxLength={field.maxLength ?? undefined}
                        disabled={disabled}
                        invalid={Boolean(error)}
                        describedById={described}
                        onChange={onChange}
                        testId={testId}
                    />
                );
        }
    })();
    return (
        <FormField id={id} label={field.label} hint={hint} error={error} testId={testId}>
            {control}
            {field.locked ? (
                <p className="text-xs text-amber-700 dark:text-amber-400" data-testid={`${testId}-locked`}>
                    🔒 {field.locked.reason}
                    {field.locked.url ? (
                        <>
                            {' '}
                            <a href={field.locked.url} className="underline" data-testid={`${testId}-locked-link`}>
                                {field.locked.url}
                            </a>
                        </>
                    ) : null}
                </p>
            ) : null}
        </FormField>
    );
}
