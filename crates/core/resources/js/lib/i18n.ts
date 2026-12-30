/**
 * Admin translations on the client (ADR-admin-shell-admin-client-i18n): the dictionary of the current locale is
 * loaded once from the versioned URL in the shared props and cached by the browser. `useT()` finds that URL itself,
 * so it translates in page components and in layouts alike.
 *
 * AI-DLC: unit admin-shell · story US-UI-007
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-007
 * @aidlc-adr ADR-admin-shell-admin-client-i18n
 */

import { usePage } from '@inertiajs/react';
import { createElement, Fragment, useEffect, useState, type ReactNode } from 'react';

/** Flat `key → text` map, as served by `GET <admin>/i18n/{locale}/{version}`. */
export type Dictionary = Readonly<Record<string, string>>;
/** Values replacing `:name` placeholders. */
export type TranslationParams = Readonly<Record<string, string | number>>;
/** Translates a key with optional placeholder values. */
export type Translate = (key: string, params?: TranslationParams) => string;

const PLACEHOLDER = /:([A-Za-z_][A-Za-z0-9_]*)/g;

/**
 * The text of `key` with `:name` placeholders replaced, as PHP's `gp247_language_render` does.
 * A missing key shows the key itself, so a gap is visible instead of breaking the page.
 */
export function translate(dictionary: Dictionary, key: string, params: TranslationParams = {}): string {
    const text = Object.prototype.hasOwnProperty.call(dictionary, key) ? dictionary[key] : undefined;
    if (text === undefined) {
        return key;
    }
    return text.replace(PLACEHOLDER, (whole, name: string) =>
        Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : whole,
    );
}

/** A label without markup: some S-Cart labels hold a drawing (`<i class=…>`) that means nothing here. */
export function plainLabel(text: string): string {
    return text
        .replace(/<[^>]*>/g, '')
        .replace(/\s+/g, ' ')
        .trim();
}

// WHY: one fetch per dictionary URL for the whole session; the URL changes when the translations do.
const loaded = new Map<string, Promise<Dictionary>>();
// WHY: dictionaries already loaded, readable synchronously so a component mounted later translates on its first render.
const resolved = new Map<string, Dictionary>();

/** Loads (once) the dictionary served at `url`. */
export function loadDictionary(url: string, fetcher: typeof fetch = fetch): Promise<Dictionary> {
    let pending = loaded.get(url);
    if (pending === undefined) {
        pending = fetcher(url, { headers: { Accept: 'application/json' } }).then(async (response) => {
            if (!response.ok) {
                throw new Error(`Admin dictionary ${url} answered ${response.status}`);
            }
            const dictionary = (await response.json()) as Dictionary;
            resolved.set(url, dictionary);
            return dictionary;
        });
        pending.catch(() => loaded.delete(url));
        loaded.set(url, pending);
    }
    return pending;
}

/** The dictionary already loaded from `url`, if any. */
export function cachedDictionary(url: string): Dictionary | undefined {
    return resolved.get(url);
}

/** Last dictionary a component received, with the URL it came from. */
export type LoadedDictionary = { url: string; dictionary: Dictionary } | null;

/**
 * Dictionary to render with: none without a URL (keys as labels); the one of `url` once loaded; meanwhile the
 * previous one (a language switch), or `null` while the very first one loads.
 */
export function currentDictionary(url: string | null, last: LoadedDictionary): Dictionary | null {
    if (url === null) {
        return {};
    }
    return cachedDictionary(url) ?? last?.dictionary ?? null;
}

/** The dictionary at `url`, loading it when needed; `null` until the first one is available. */
function useDictionary(url: string | null): Dictionary | null {
    const [last, setLast] = useState<LoadedDictionary>(null);
    useEffect(() => {
        if (url === null || cachedDictionary(url) !== undefined) {
            return;
        }
        let current = true;
        loadDictionary(url)
            .then((dictionary) => current && setLast({ url, dictionary }))
            // WHY: without a dictionary the page still works with keys as labels.
            .catch(() => current && setLast({ url, dictionary: {} }));
        return () => {
            current = false;
        };
    }, [url]);
    return currentDictionary(url, last);
}

/** Renders `children` once the dictionary at `url` is loaded (at once, with keys as labels, without a URL). */
export function I18nProvider({
    url,
    children,
    fallback = null,
}: {
    url: string | null;
    children: ReactNode;
    fallback?: ReactNode;
}) {
    const dictionary = useDictionary(url);
    return createElement(Fragment, null, dictionary === null ? fallback : children);
}

/**
 * The translate function of the current admin page. It reads the dictionary URL from the shared props itself, so
 * it works in a page component as well as inside the layout the page renders (the layout's {@link I18nProvider}
 * only holds the frame back until the dictionary is there).
 */
export function useT(): Translate {
    const { i18n } = usePage<{ i18n?: { url: string | null } }>().props;
    const dictionary = useDictionary(i18n?.url ?? null) ?? {};
    return (key, params) => translate(dictionary, key, params);
}
