/**
 * Free keywords typed or picked from existing ones, posted as one comma-separated text (the server finds or creates
 * each keyword): each keyword shows as a removable chip.
 *
 * AI-DLC: unit admin-shell · story US-AUI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-AUI-004
 * @aidlc-story US-UI-003
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { useState, type KeyboardEvent } from 'react';

type TagInputProps = {
    id: string;
    /** Comma-separated keywords. */
    value: string;
    /** Existing keywords offered while typing. */
    suggestions: string[];
    placeholder?: string;
    disabled?: boolean;
    invalid?: boolean;
    describedById?: string;
    onChange: (value: string) => void;
    testId: string;
};

/** Keywords of a comma-separated text, trimmed, empty ones dropped, each kept once (case-insensitive). */
export function splitTags(value: string): string[] {
    const seen = new Set<string>();
    return value
        .split(',')
        .map((tag) => tag.trim())
        .filter((tag) => {
            const key = tag.toLowerCase();
            if (tag === '' || seen.has(key)) {
                return false;
            }
            seen.add(key);
            return true;
        });
}

/** `tags` as the posted text. */
export function joinTags(tags: string[]): string {
    return tags.join(', ');
}

/** Chips plus a text box; Enter or a comma adds the typed keyword. */
export function TagInput({
    id,
    value,
    suggestions,
    placeholder,
    disabled,
    invalid,
    describedById,
    onChange,
    testId,
}: TagInputProps) {
    const [draft, setDraft] = useState('');
    const tags = splitTags(value);
    const add = (raw: string) => {
        const next = splitTags(joinTags([...tags, raw]));
        onChange(joinTags(next));
        setDraft('');
    };
    const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
        if ((event.key === 'Enter' || event.key === ',') && draft.trim() !== '') {
            event.preventDefault();
            add(draft);
        } else if (event.key === 'Backspace' && draft === '' && tags.length > 0) {
            onChange(joinTags(tags.slice(0, -1)));
        }
    };
    return (
        <div
            className={`flex min-h-11 flex-wrap items-center gap-2 rounded-md border focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-brand-600 dark:focus-within:outline-brand-300 px-2 py-1.5 ${
                invalid ? 'border-red-600 dark:border-red-400' : 'border-field dark:border-gray-500'
            }`}
            data-testid={testId}
        >
            {tags.map((tag) => (
                <span
                    key={tag}
                    className="inline-flex items-center gap-1 rounded bg-brand-50 px-2 py-0.5 text-sm text-brand-800 dark:bg-brand-900/40 dark:text-brand-200"
                    data-testid={`${testId}-chip`}
                >
                    {tag}
                    {disabled ? null : (
                        <button
                            type="button"
                            aria-label={`× ${tag}`}
                            onClick={() => onChange(joinTags(tags.filter((other) => other !== tag)))}
                            className="text-brand-500 hover:text-brand-800"
                            data-testid={`${testId}-remove`}
                        >
                            ×
                        </button>
                    )}
                </span>
            ))}
            <input
                id={id}
                value={draft}
                list={`${id}-suggestions`}
                placeholder={placeholder}
                disabled={disabled}
                aria-invalid={invalid || undefined}
                aria-describedby={describedById}
                onChange={(event) => {
                    const typed = event.target.value;
                    if (typed.endsWith(',')) {
                        add(typed.slice(0, -1));
                    } else {
                        setDraft(typed);
                    }
                }}
                onKeyDown={onKeyDown}
                onBlur={() => (draft.trim() !== '' ? add(draft) : undefined)}
                className="min-w-[8rem] flex-1 border-0 bg-transparent p-1 text-sm focus:outline-none focus:ring-0"
                data-testid={`${testId}-input`}
            />
            <datalist id={`${id}-suggestions`}>
                {suggestions
                    .filter((suggestion) => !tags.some((tag) => tag.toLowerCase() === suggestion.toLowerCase()))
                    .map((suggestion) => (
                        <option key={suggestion} value={suggestion} />
                    ))}
            </datalist>
        </div>
    );
}
