/**
 * The fields of a configuration form section as the core describes them (`config_form::view`), for the shipping
 * screens that need their own layout around them (the shipping tab, carrier settings).
 *
 * AI-DLC: unit shop-shipping · story US-shop-shipping-origin-config
 * @aidlc-unit shop-shipping
 * @aidlc-story US-shop-shipping-origin-config
 */

import { FormField, Input, Select, Textarea, Toggle, describedBy } from '@gp247-core/components/fields';

/** A field of a configuration form. */
export type FieldView = {
    key: string;
    label: string;
    hint: string | null;
    kind: 'text' | 'textarea' | 'email' | 'number' | 'bool' | 'select' | 'secret';
    maxLength: number | null;
    min: number | null;
    max: number | null;
    options: { value: string; label: string }[];
    value: string | null;
    readOnly: boolean;
};

/** A section of a configuration form. */
export type SectionView = { id: string; title: string; hint: string | null; fields: FieldView[] };

/** A form as the core describes it. */
export type FormView = { key: string; title: string; sections: SectionView[] };

/** The values a form starts from. */
export function initialValues(form: FormView): Record<string, string> {
    const values: Record<string, string> = {};
    for (const section of form.sections) {
        for (const field of section.fields) {
            values[field.key] = field.value ?? '';
        }
    }
    return values;
}

type FieldProps = {
    field: FieldView;
    value: string;
    error?: string;
    readOnly: boolean;
    testId: string;
    onChange: (value: string) => void;
};

/** One field, by kind. */
export function ConfigField({ field, value, error, readOnly, testId, onChange }: FieldProps) {
    const id = `cfg-${field.key}`;
    const described = describedBy(id, field.hint, error);
    const disabled = readOnly || field.readOnly;
    if (field.kind === 'bool') {
        return (
            <FormField id={id} label={field.label} hint={field.hint} error={error} testId={testId}>
                <Toggle
                    id={id}
                    checked={value === '1'}
                    label={field.label}
                    disabled={disabled}
                    describedById={described}
                    testId={testId}
                    onChange={(checked) => onChange(checked ? '1' : '0')}
                />
            </FormField>
        );
    }
    return (
        <FormField id={id} label={field.label} hint={field.hint} error={error} testId={testId}>
            {field.kind === 'select' ? (
                <Select
                    id={id}
                    value={value}
                    options={field.options}
                    invalid={Boolean(error)}
                    describedById={described}
                    disabled={disabled}
                    testId={testId}
                    onChange={onChange}
                />
            ) : field.kind === 'textarea' ? (
                <Textarea
                    id={id}
                    value={value}
                    invalid={Boolean(error)}
                    describedById={described}
                    disabled={disabled}
                    maxLength={field.maxLength ?? undefined}
                    testId={testId}
                    onChange={onChange}
                />
            ) : (
                <Input
                    id={id}
                    type={field.kind === 'number' ? 'number' : 'text'}
                    value={value}
                    min={field.min ?? undefined}
                    max={field.max ?? undefined}
                    maxLength={field.maxLength ?? undefined}
                    invalid={Boolean(error)}
                    describedById={described}
                    disabled={disabled}
                    testId={testId}
                    onChange={onChange}
                />
            )}
        </FormField>
    );
}
