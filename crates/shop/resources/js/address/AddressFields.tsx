/**
 * The admin address block (ADR-shop-address-form-block-react-jinja): every field of the resolved field set in its
 * order — typed fields as inputs, list fields as searchable comboboxes loaded level by level from the read-only
 * address endpoints, a postcode lookup that fills the fields it knows. Names go in `<field>`, codes in
 * `<field>_code`; the server checks both. A failing list, or a parent typed by hand, turns the field into a
 * typed input.
 *
 * AI-DLC: unit shop-address · story US-shop-address-dependent-select
 * @aidlc-unit shop-address
 * @aidlc-story US-shop-address-dependent-select
 * @aidlc-story US-shop-address-postcode-lookup
 * @aidlc-story US-shop-address-free-text-fallback
 * @aidlc-adr ADR-shop-address-form-block-react-jinja
 */

import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { Button } from '@gp247-core/components/Button';
import { FormField, Input } from '@gp247-core/components/fields';
import {
    applySuggestion,
    changeCountry,
    choose,
    endpointUrl,
    filterChoices,
    moveHighlight,
    parentTyped,
    waitsForParent,
} from './combobox';
import type {
    AddressField,
    AddressOption,
    AddressSchema,
    AddressSuggestion,
    AddressValues,
    LookupAnswer,
    OptionsAnswer,
} from './types';

/** Texts of the block, rendered by the server in the shopper's language. */
export type BlockTexts = {
    search: string;
    noMatch: string;
    lookup: string;
    lookupChoose: string;
    lookupNone: string;
    lookupFallback: string;
    /** Shown under a mapped field whose value has no code (saved before matching, or typed). */
    unmatched?: string;
};

type AddressFieldsProps = {
    schema: AddressSchema;
    /** Base URL of the address endpoints (`/address`). */
    endpoint: string;
    /** Language of the lists (part of the URL so a language switch is not served from the browser cache). */
    locale: string;
    values: AddressValues;
    onChange: (values: AddressValues) => void;
    texts: BlockTexts;
    /** Countries of the shop for the country field (typed input when absent). */
    countries?: AddressOption[];
    errors?: Record<string, string | undefined>;
    /** `<area>` of the `data-testid` values (`<area>-address-<field>`). */
    testArea: string;
};

/** Fetches JSON from an address endpoint; any failure reads as `null`. */
async function getJson<T>(url: string): Promise<T | null> {
    try {
        const response = await fetch(url, { headers: { Accept: 'application/json' } });
        return response.ok ? ((await response.json()) as T) : null;
    } catch {
        return null;
    }
}

/** The fields of an address form. */
export function AddressFields(props: AddressFieldsProps) {
    const { schema, errors = {}, testArea } = props;
    const fields = schema.fields.filter((f) => f.show);
    return (
        <div className="space-y-4" data-testid={`${testArea}-address`}>
            {fields.map((field) => (
                <AddressFieldRow
                    key={field.name}
                    {...props}
                    field={field}
                    fields={fields}
                    error={errors[field.name] ?? errors[`${field.name}_code`]}
                    testId={`${testArea}-address-${field.name}`}
                />
            ))}
        </div>
    );
}

type RowProps = AddressFieldsProps & {
    field: AddressField;
    fields: AddressField[];
    error?: string;
    testId: string;
};

/** One field: input, combobox or postcode lookup. */
function AddressFieldRow(props: RowProps) {
    const { field, fields, values, onChange, error, testId } = props;
    const id = useId();
    const typed = (value: string) =>
        onChange(
            field.name === 'country'
                ? changeCountry(fields, values, value)
                : { ...values, [field.name]: value, [`${field.name}_code`]: '' },
        );
    const unmatched =
        field.component !== null &&
        field.input === 'select' &&
        (values[field.name] ?? '').trim() !== '' &&
        (values[`${field.name}_code`] ?? '') === '';
    const control =
        field.name === 'country' && props.countries && props.countries.length > 0 ? (
            <CountryPicker {...props} id={id} countries={props.countries} />
        ) : field.input === 'select' && !parentTyped(field, values) ? (
            <Combobox {...props} id={id} />
        ) : field.input === 'lookup' ? (
            <PostcodeLookup {...props} id={id} />
        ) : (
            <Input
                id={id}
                name={field.name}
                value={values[field.name] ?? ''}
                readOnly={field.input === 'text' && !field.editable}
                required={field.required}
                invalid={Boolean(error)}
                testId={testId}
                onChange={typed}
            />
        );
    return (
        <FormField id={id} label={field.required ? `${field.label} *` : field.label} error={error} testId={testId}>
            {control}
            {field.component ? (
                <input type="hidden" name={`${field.name}_code`} value={values[`${field.name}_code`] ?? ''} />
            ) : null}
            {unmatched && props.texts.unmatched ? (
                <p className="text-xs text-amber-700 dark:text-amber-400" data-testid={`${testId}-unmatched`}>
                    {props.texts.unmatched}
                </p>
            ) : null}
        </FormField>
    );
}

/** A searchable list of the provider, loaded for the chosen parent; typed when the list cannot be loaded. */
function Combobox(props: RowProps & { id: string }) {
    const { field, fields, schema, endpoint, locale, values, onChange, texts, error, testId, id } = props;
    const parentCode = field.parent_field ? (values[`${field.parent_field}_code`] ?? '') : '';
    const waiting = waitsForParent(field, values);
    const [answer, setAnswer] = useState<OptionsAnswer | null>(null);

    useEffect(() => {
        if (waiting || !schema.country || !field.component) {
            setAnswer(null);
            return;
        }
        // WHY: a slower answer for a previous parent must not replace the list of the current one.
        let current = true;
        void getJson<OptionsAnswer>(
            endpointUrl(endpoint, 'options', {
                country: schema.country,
                component: field.component,
                parent: parentCode,
                lang: locale,
            }),
        ).then((loaded) => {
            if (current) {
                setAnswer(loaded ?? { options: [], fallback: true });
            }
        });
        return () => {
            current = false;
        };
    }, [endpoint, locale, schema.country, field.component, parentCode, waiting]);

    if (answer?.fallback) {
        return (
            <Input
                id={id}
                name={field.name}
                value={values[field.name] ?? ''}
                required={field.required}
                invalid={Boolean(error)}
                testId={testId}
                onChange={(value) => onChange({ ...values, [field.name]: value, [`${field.name}_code`]: '' })}
            />
        );
    }
    return (
        <SearchList
            id={id}
            name={field.name}
            value={values[field.name] ?? ''}
            options={answer?.options ?? []}
            required={field.required}
            disabled={waiting}
            invalid={Boolean(error)}
            texts={texts}
            testId={testId}
            onPick={(option) => onChange(choose(fields, values, field.name, option))}
        />
    );
}

/** The country of the address, searchable among the countries of the shop (`country` holds the code). */
function CountryPicker(props: RowProps & { id: string; countries: AddressOption[] }) {
    const { field, fields, values, onChange, texts, error, testId, id, countries } = props;
    const code = values.country ?? '';
    const name = countries.find((c) => c.code === code)?.name ?? code;
    return (
        <>
            <SearchList
                id={id}
                value={name}
                options={countries}
                required={field.required}
                invalid={Boolean(error)}
                texts={texts}
                testId={testId}
                onPick={(option) => onChange(changeCountry(fields, values, option.code))}
            />
            <input type="hidden" name="country" value={code} />
        </>
    );
}

type SearchListProps = {
    id: string;
    /** Form name of the visible input (omitted when a hidden input carries the value). */
    name?: string;
    value: string;
    options: AddressOption[];
    required: boolean;
    disabled?: boolean;
    invalid: boolean;
    texts: BlockTexts;
    testId: string;
    onPick: (option: AddressOption) => void;
};

/** A combobox: type to filter (accents and case ignored), ↑ ↓ Enter Esc; typing without picking keeps the value. */
function SearchList({ id, name, value, options, required, disabled, invalid, texts, testId, onPick }: SearchListProps) {
    const [query, setQuery] = useState<string | null>(null);
    const [open, setOpen] = useState(false);
    const [highlight, setHighlight] = useState(-1);
    const choices = filterChoices(options, query ?? '');
    const optionId = (index: number) => `${id}-option-${index}`;
    const pick = (option: AddressOption) => {
        onPick(option);
        setQuery(null);
        setOpen(false);
    };
    const onKey = (event: KeyboardEvent<HTMLInputElement>) => {
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
            event.preventDefault();
            setOpen(true);
            setHighlight(moveHighlight(highlight, event.key, choices.length));
        } else if (event.key === 'Enter' && open && highlight >= 0 && choices[highlight]) {
            event.preventDefault();
            pick(choices[highlight]);
        } else if (event.key === 'Escape') {
            setOpen(false);
            setQuery(null);
        }
    };
    const listId = `${id}-list`;
    return (
        <div className="relative">
            <input
                id={id}
                name={name}
                role="combobox"
                aria-expanded={open}
                aria-controls={listId}
                aria-autocomplete="list"
                aria-activedescendant={open && highlight >= 0 ? optionId(highlight) : undefined}
                aria-invalid={invalid || undefined}
                autoComplete="off"
                required={required}
                disabled={disabled}
                placeholder={texts.search}
                value={query ?? value}
                onChange={(event) => {
                    setQuery(event.target.value);
                    setOpen(true);
                    setHighlight(-1);
                }}
                onFocus={() => setOpen(true)}
                onBlur={() => {
                    // WHY: typing without picking keeps the previous value (the list decides).
                    setOpen(false);
                    setQuery(null);
                }}
                onKeyDown={onKey}
                data-testid={testId}
                className="block w-full rounded-md border-0 px-3 py-1.5 text-sm text-gray-900 ring-1 ring-gray-300 ring-inset focus:ring-2 focus:ring-brand-600 disabled:bg-gray-100 dark:bg-gray-900 dark:text-gray-100 dark:ring-gray-600"
            />
            {open && !disabled ? (
                <ul
                    id={listId}
                    role="listbox"
                    className="absolute z-10 mt-1 max-h-60 w-full overflow-auto rounded-md bg-white py-1 text-sm shadow-lg ring-1 ring-black/5 dark:bg-gray-800"
                    data-testid={`${testId}-list`}
                >
                    {choices.length === 0 ? (
                        <li className="px-3 py-2 text-gray-500 dark:text-gray-400">{texts.noMatch}</li>
                    ) : (
                        choices.map((option, index) => (
                            <li
                                key={option.code}
                                id={optionId(index)}
                                role="option"
                                aria-selected={index === highlight}
                                onMouseDown={(event) => {
                                    event.preventDefault();
                                    pick(option);
                                }}
                                className={`cursor-pointer px-3 py-2 ${index === highlight ? 'bg-brand-600 text-white' : 'text-gray-900 dark:text-gray-100'}`}
                                data-testid={`${testId}-option-${option.code}`}
                            >
                                {option.name}
                            </li>
                        ))
                    )}
                </ul>
            ) : null}
        </div>
    );
}

/** A postcode input with a lookup button. */
function PostcodeLookup(props: RowProps & { id: string }) {
    const { field, fields, schema, endpoint, locale, values, onChange, texts, error, testId, id } = props;
    const [message, setMessage] = useState<string | null>(null);
    const [suggestions, setSuggestions] = useState<AddressSuggestion[]>([]);
    const [busy, setBusy] = useState(false);
    // WHY: the lookup is asynchronous; it must apply to the values as they are when it answers.
    const latest = useRef(values);
    latest.current = values;
    const apply = (suggestion: AddressSuggestion) => onChange(applySuggestion(fields, latest.current, suggestion));
    const run = async () => {
        if (!schema.country) {
            return;
        }
        setBusy(true);
        const answer = await getJson<LookupAnswer>(
            endpointUrl(endpoint, 'lookup', {
                country: schema.country,
                postcode: latest.current[field.name] ?? '',
                lang: locale,
            }),
        );
        setBusy(false);
        setSuggestions([]);
        if (!answer || answer.fallback) {
            setMessage(texts.lookupFallback);
        } else if (answer.suggestions.length === 0) {
            setMessage(texts.lookupNone);
        } else if (answer.suggestions.length === 1) {
            setMessage(null);
            apply(answer.suggestions[0]);
        } else {
            setMessage(texts.lookupChoose);
            setSuggestions(answer.suggestions);
        }
    };
    return (
        <div className="space-y-2">
            <div className="flex gap-2">
                <Input
                    id={id}
                    name={field.name}
                    value={values[field.name] ?? ''}
                    required={field.required}
                    invalid={Boolean(error)}
                    testId={testId}
                    onChange={(value) => onChange({ ...values, [field.name]: value })}
                />
                <Button variant="secondary" busy={busy} onClick={() => void run()} testId={`${testId}-lookup`}>
                    {texts.lookup}
                </Button>
            </div>
            {message ? (
                <p className="text-sm text-gray-600 dark:text-gray-300" data-testid={`${testId}-message`}>
                    {message}
                </p>
            ) : null}
            {suggestions.map((suggestion, index) => (
                <Button
                    key={index}
                    variant="ghost"
                    onClick={() => {
                        apply(suggestion);
                        setSuggestions([]);
                        setMessage(null);
                    }}
                    testId={`${testId}-suggestion-${index}`}
                >
                    {Object.values(suggestion.components)
                        .map((c) => c.name)
                        .join(', ')}
                </Button>
            ))}
        </div>
    );
}
