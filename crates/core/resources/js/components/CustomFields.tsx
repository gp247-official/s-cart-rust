/**
 * The custom fields of an entity form (`custom_fields.<code>` in the posted form), drawn by input kind. Values are
 * shown as stored text and escaped by React; a password value is never sent to the page, a blank one keeps it.
 *
 * @aidlc-unit admin-shell
 * @aidlc-story US-CMP-custom-field-hardening
 * @aidlc-adr ADR-shop-admin-custom-field-seam
 */

import { useT } from '../lib/i18n';
import type { CustomFieldValue } from '../lib/customField';
import { describedBy, FormField, Input, Select, Textarea } from './fields';

/** A custom field as the server describes it. */
export type CustomFieldView = {
    code: string;
    label: string;
    option: string;
    required: boolean;
    choices: { value: string; label: string }[];
    value: string;
    passwordSet: boolean | null;
};

type CustomFieldsProps = {
    fields: CustomFieldView[];
    values: Record<string, CustomFieldValue>;
    errors: Partial<Record<string, string>>;
    disabled?: boolean;
    onChange: (code: string, value: CustomFieldValue) => void;
    testId: string;
};

/** HTML input type of a single-line kind. */
function inputType(option: string): string {
    return ['number', 'date', 'month', 'week', 'time', 'email', 'password', 'url', 'color'].includes(option)
        ? option
        : 'text';
}

/** Every custom field of the form, or nothing when the entity has none. */
export function CustomFields({ fields, values, errors, disabled, onChange, testId }: CustomFieldsProps) {
    const t = useT();
    if (fields.length === 0) {
        return null;
    }
    return (
        <div className="grid gap-4 md:grid-cols-2" data-testid={testId}>
            {fields.map((field) => {
                const id = `custom-field-${field.code}`;
                const error = errors[`custom_fields.${field.code}`];
                const fieldTestId = `${testId}-${field.code}`;
                const hint =
                    field.option === 'password' && field.passwordSet ? t('admin.custom_field.password_kept') : null;
                const described = describedBy(id, hint, error);
                const label = field.required ? `${field.label} *` : field.label;
                const value = values[field.code] ?? (field.option === 'checkbox' ? [] : '');
                const text = Array.isArray(value) ? value.join(',') : value;
                const control = (() => {
                    switch (field.option) {
                        case 'textarea':
                            return (
                                <Textarea
                                    id={id}
                                    value={text}
                                    disabled={disabled}
                                    invalid={Boolean(error)}
                                    describedById={described}
                                    onChange={(next) => onChange(field.code, next)}
                                    testId={fieldTestId}
                                />
                            );
                        case 'select':
                            return (
                                <Select
                                    id={id}
                                    value={text}
                                    options={[{ value: '', label: '--' }, ...field.choices]}
                                    disabled={disabled}
                                    invalid={Boolean(error)}
                                    describedById={described}
                                    onChange={(next) => onChange(field.code, next)}
                                    testId={fieldTestId}
                                />
                            );
                        case 'radio':
                        case 'checkbox': {
                            const chosen = Array.isArray(value) ? value : value === '' ? [] : [value];
                            const toggle = (choice: string) =>
                                field.option === 'radio'
                                    ? onChange(field.code, choice)
                                    : onChange(
                                          field.code,
                                          chosen.includes(choice)
                                              ? chosen.filter((item) => item !== choice)
                                              : [...chosen, choice],
                                      );
                            return (
                                <div
                                    className="flex flex-wrap gap-4"
                                    role={field.option === 'radio' ? 'radiogroup' : 'group'}
                                    aria-describedby={described}
                                    data-testid={fieldTestId}
                                >
                                    {field.choices.map((choice) => (
                                        <label key={choice.value} className="flex items-center gap-2 text-sm">
                                            <input
                                                type={field.option}
                                                name={id}
                                                checked={chosen.includes(choice.value)}
                                                disabled={disabled}
                                                onChange={() => toggle(choice.value)}
                                                data-testid={`${fieldTestId}-${choice.value}`}
                                            />
                                            {choice.label}
                                        </label>
                                    ))}
                                </div>
                            );
                        }
                        default:
                            return (
                                <Input
                                    id={id}
                                    type={inputType(field.option)}
                                    autoComplete={field.option === 'password' ? 'new-password' : undefined}
                                    value={text}
                                    disabled={disabled}
                                    invalid={Boolean(error)}
                                    describedById={described}
                                    onChange={(next) => onChange(field.code, next)}
                                    testId={fieldTestId}
                                />
                            );
                    }
                })();
                return (
                    <FormField key={field.code} id={id} label={label} hint={hint} error={error} testId={fieldTestId}>
                        {control}
                    </FormField>
                );
            })}
        </div>
    );
}
