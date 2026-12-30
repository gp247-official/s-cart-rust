/**
 * Several page types for a layout block (ADR-front-admin-layout-block-pickers decisions 1–2): the declared page
 * types as checkboxes, `*` for every page, and a box to add a token a template or plugin emits but has not
 * declared. The server keeps only well-formed tokens.
 *
 * AI-DLC: unit front-admin · story US-FADM-004
 * @aidlc-unit front-admin
 * @aidlc-story US-FADM-004
 * @aidlc-adr ADR-front-admin-layout-block-pickers
 */

import { useState } from 'react';
import { Button } from '@gp247-core/components/Button';
import { FormField, Input, type SelectOption } from '@gp247-core/components/fields';
import { useT } from '@gp247-core/lib/i18n';

type TokenMultiSelectProps = {
    id: string;
    label: string;
    options: SelectOption[];
    value: string[];
    error?: string;
    disabled?: boolean;
    onChange: (value: string[]) => void;
    testId: string;
};

/** Whether `token` may be added by hand (lower-case letters, digits and `_`). */
export function customToken(token: string): boolean {
    return /^[a-z0-9_]{1,100}$/.test(token);
}

/** Checkboxes of the declared choices plus custom tokens. */
export function TokenMultiSelect({
    id,
    label,
    options,
    value,
    error,
    disabled,
    onChange,
    testId,
}: TokenMultiSelectProps) {
    const t = useT();
    const [typed, setTyped] = useState('');
    const known = options.map((option) => option.value);
    const custom = value.filter((token) => !known.includes(token));
    const toggle = (token: string, on: boolean) =>
        onChange(on ? [...value.filter((v) => v !== token), token] : value.filter((v) => v !== token));
    const add = () => {
        const token = typed.trim();
        if (customToken(token) && !value.includes(token)) {
            onChange([...value, token]);
        }
        setTyped('');
    };
    return (
        <FormField
            id={id}
            label={label}
            hint={t('admin.front_admin.layout_block.custom_page_hint')}
            error={error}
            testId={testId}
        >
            <div className="space-y-1" role="group" aria-labelledby={id}>
                {[...options, ...custom.map((token) => ({ value: token, label: token }))].map((option) => (
                    <label key={option.value} className="flex items-center gap-2 text-sm">
                        <input
                            type="checkbox"
                            checked={value.includes(option.value)}
                            disabled={disabled}
                            onChange={(event) => toggle(option.value, event.target.checked)}
                            data-testid={`${testId}-${option.value === '*' ? 'all' : option.value}`}
                        />
                        <span>{option.label}</span>
                    </label>
                ))}
            </div>
            <div className="mt-2 flex gap-2">
                <Input
                    id={`${id}-custom`}
                    value={typed}
                    maxLength={100}
                    disabled={disabled}
                    placeholder="news_detail"
                    onChange={setTyped}
                    testId={`${testId}-custom`}
                />
                <Button
                    variant="secondary"
                    onClick={add}
                    disabled={disabled || !customToken(typed.trim())}
                    testId={`${testId}-custom-add`}
                >
                    {t('action.add')}
                </Button>
            </div>
        </FormField>
    );
}
