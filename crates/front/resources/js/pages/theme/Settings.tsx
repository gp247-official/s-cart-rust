/**
 * Settings of the store's template (`front::theme/Settings`, US-FADM-template-customize-entry): one field per
 * option the template's manifest declares; an empty field goes back to the template default. The server checks
 * every value against the option's kind (ADR-front-admin-theme-options-storage).
 *
 * AI-DLC: unit front-admin · story US-FADM-template-customize-entry
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-template-customize-entry
 * @aidlc-adr ADR-front-admin-theme-options-storage
 */

import { Link, useForm } from '@inertiajs/react';
import { type FormEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { Card } from '@gp247-core/components/Card';
import { FormField, Input, Select } from '@gp247-core/components/fields';
import AdminLayout from '@gp247-core/layouts/AdminLayout';
import { useT } from '@gp247-core/lib/i18n';

/** An option of the template. */
type OptionField = {
    key: string;
    kind: 'text' | 'color' | 'select' | 'boolean' | 'number';
    label: string;
    choices: string[];
    default: string;
    value: string;
};

type SettingsProps = { theme: { key: string; name: string; version: string; options: OptionField[] } };

/** Settings page. */
export default function ThemeSettingsPage({ theme }: SettingsProps) {
    const t = useT();
    const form = useForm<{ options: Record<string, string> }>({
        options: Object.fromEntries(theme.options.map((option) => [option.key, option.value])),
    });
    const errors = form.errors as Partial<Record<string, string>>;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(window.location.pathname, { preserveScroll: true });
    };
    const set = (key: string, value: string) => form.setData('options', { ...form.data.options, [key]: value });
    return (
        <AdminLayout titleKey="admin.menu_titles.template_customize">
            <Card title={`${theme.name} · ${theme.version}`} testId="front-admin-theme-settings">
                <form onSubmit={submit} noValidate className="space-y-4">
                    {theme.options.map((option) => {
                        const id = `front-admin-theme-option-${option.key}`;
                        const error = errors[`options.${option.key}`];
                        const value = form.data.options[option.key] ?? '';
                        const hint = option.default
                            ? t('admin.front_admin.theme.default', { value: option.default })
                            : null;
                        const { label } = option;
                        if (option.kind === 'select' || option.kind === 'boolean') {
                            const choices =
                                option.kind === 'boolean'
                                    ? [
                                          { value: '1', label: t('admin.on') },
                                          { value: '0', label: t('admin.off') },
                                      ]
                                    : option.choices.map((choice) => ({ value: choice, label: choice }));
                            return (
                                <FormField key={option.key} id={id} label={label} hint={hint} error={error} testId={id}>
                                    <Select
                                        id={id}
                                        value={value}
                                        options={[
                                            { value: '', label: t('admin.front_admin.theme.use_default') },
                                            ...choices,
                                        ]}
                                        invalid={Boolean(error)}
                                        onChange={(next) => set(option.key, next)}
                                        testId={id}
                                    />
                                </FormField>
                            );
                        }
                        return (
                            <FormField key={option.key} id={id} label={label} hint={hint} error={error} testId={id}>
                                <div className="flex items-center gap-2">
                                    <Input
                                        id={id}
                                        value={value}
                                        maxLength={option.kind === 'text' ? 1000 : 30}
                                        inputMode={option.kind === 'number' ? 'decimal' : undefined}
                                        placeholder={option.default}
                                        invalid={Boolean(error)}
                                        onChange={(next) => set(option.key, next)}
                                        testId={id}
                                    />
                                    {option.kind === 'color' ? (
                                        <input
                                            type="color"
                                            aria-label={label}
                                            value={
                                                /^#[0-9a-fA-F]{6}$/.test(value) ? value : option.default || '#000000'
                                            }
                                            onChange={(event) => set(option.key, event.target.value)}
                                            data-testid={`${id}-picker`}
                                        />
                                    ) : null}
                                </div>
                            </FormField>
                        );
                    })}
                    <div className="flex justify-between">
                        <Link
                            href="../theme"
                            className="inline-flex min-h-6 items-center text-sm text-brand-700 hover:underline dark:text-brand-300"
                            data-testid="front-admin-theme-back"
                        >
                            {t('admin.menu_titles.template_customize')}
                        </Link>
                        <Button type="submit" busy={form.processing} testId="front-admin-theme-save">
                            {t('action.save')}
                        </Button>
                    </div>
                </form>
            </Card>
        </AdminLayout>
    );
}
