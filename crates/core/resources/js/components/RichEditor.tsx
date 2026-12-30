/**
 * HTML field with a rich text editor (S-Cart PHP `rich-editor`): content is written as it looks, with pictures from the
 * media library, or as its source.
 *
 * Content is only ever changed by somebody typing. What the editor could not keep — scripts, forms, event handlers —
 * opens as source, and becomes editable as text once the administrator agrees to lose it.
 *
 * AI-DLC: unit admin-shell · story US-UI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-004
 * @aidlc-adr ADR-admin-shell-rich-editor
 */

import { usePage } from '@inertiajs/react';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { useCan } from '../lib/can';
import { loadDictionary, translate, useT } from '../lib/i18n';
import { losesMarkup } from '../lib/richEditor';
import type { AdminSharedProps } from '../lib/types';
import { Button } from './Button';
import { ConfirmDialog } from './ConfirmDialog';
import { describedBy, FormField, Textarea } from './fields';
import { MediaDialog } from './MediaPicker';
import { useMediaBase } from './media/MediaBrowser';
import type { Editor } from './richEditor/setup';

type RichEditorProps = {
    id: string;
    label: string;
    value: string;
    onChange: (value: string) => void;
    /** Category of the media library pictures come from. */
    category: string;
    /** Store of the record; empty for the shared part. */
    store?: string;
    /** The record's store is still to be chosen, and with it the folder of the pictures. */
    awaitingStore?: boolean;
    hint?: string | null;
    error?: string;
    disabled?: boolean;
    maxLength?: number;
    /** Height of the source, in lines. */
    rows?: number;
    testId: string;
};

/** How the content is shown: written as it looks, or as source — by choice, for safety, or for want of the editor. */
type Mode = 'editor' | 'source' | 'unsafe' | 'unavailable';

/** Whether the admin area is dark, as it is switched. */
function useDark(): boolean {
    return useSyncExternalStore(
        (changed) => {
            const observer = new MutationObserver(changed);
            observer.observe(document.documentElement, { attributeFilter: ['class'] });
            return () => observer.disconnect();
        },
        () => document.documentElement.classList.contains('dark'),
        () => false,
    );
}

/** The field. */
export function RichEditor(props: RichEditorProps) {
    const { id, label, value, onChange, category, store = '', awaitingStore = false, hint, error, testId } = props;
    const { disabled = false, maxLength, rows = 12 } = props;
    const t = useT();
    const [mode, setMode] = useState<Mode>('editor');
    const [asking, setAsking] = useState(false);
    const [previewing, setPreviewing] = useState(false);
    /** The administrator agreed to lose what the editor cannot keep. */
    const [accepting, setAccepting] = useState(false);
    /** Counts the contents that came from outside, each of which gets an editor of its own. */
    const [arrival, setArrival] = useState(0);
    const known = useRef(value);
    const change = (next: string) => {
        known.current = next;
        onChange(next);
    };
    useEffect(() => {
        if (known.current !== value) {
            // Another record or language is shown now; what was decided about the last one does not count for it.
            known.current = value;
            setArrival((count) => count + 1);
            setAccepting(false);
            setMode((current) => (current === 'unsafe' ? 'editor' : current));
        }
    }, [value]);
    const { locale } = usePage<AdminSharedProps>().props;
    const dark = useDark();
    const editing = mode === 'editor' && !disabled;

    return (
        <FormField id={id} label={label} hint={hint} error={error} testId={testId}>
            {editing ? (
                <EditorArea
                    key={`${locale}-${dark}-${arrival}`}
                    id={id}
                    label={label}
                    value={value}
                    accepting={accepting}
                    locale={locale}
                    dark={dark}
                    description={[hint, error].filter(Boolean).join(' ')}
                    invalid={Boolean(error)}
                    onChange={change}
                    category={category}
                    store={store}
                    awaitingStore={awaitingStore}
                    onLoses={() => setMode('unsafe')}
                    onUnavailable={() => setMode('unavailable')}
                    testId={testId}
                />
            ) : (
                <Textarea
                    id={id}
                    value={value}
                    rows={rows}
                    maxLength={maxLength}
                    disabled={disabled}
                    invalid={Boolean(error)}
                    describedById={describedBy(id, hint, error)}
                    onChange={change}
                    testId={testId}
                />
            )}
            {mode === 'unsafe' || mode === 'unavailable' ? (
                <p className="mt-2 text-sm text-gray-600 dark:text-gray-300" data-testid={`${testId}-why-source`}>
                    {t(`admin.editor.${mode}`)}
                </p>
            ) : null}
            <div className="mt-2 flex flex-wrap gap-2">
                {disabled ? null : (
                    <Button
                        variant="ghost"
                        onClick={() => {
                            if (mode === 'editor') {
                                setAccepting(false);
                                setMode('source');
                            } else if (mode === 'unsafe') {
                                setAsking(true);
                            } else {
                                setMode('editor');
                            }
                        }}
                        testId={`${testId}-mode`}
                    >
                        {t(editing ? 'admin.editor.show_source' : 'admin.editor.show_editor')}
                    </Button>
                )}
                {editing ? null : (
                    <Button
                        variant="ghost"
                        onClick={() => setPreviewing(!previewing)}
                        aria-expanded={previewing}
                        testId={`${testId}-preview-toggle`}
                    >
                        {t('admin.editor.preview')}
                    </Button>
                )}
            </div>
            {previewing && !editing ? (
                // WHY: an empty sandbox runs no script and cannot reach the admin session.
                <iframe
                    title={t('admin.editor.preview')}
                    sandbox=""
                    srcDoc={value}
                    className="mt-2 h-64 w-full rounded border border-gray-200 bg-white dark:bg-gray-800 dark:border-gray-700"
                    data-testid={`${testId}-preview`}
                />
            ) : null}
            <ConfirmDialog
                open={asking}
                message={t('admin.editor.lose_confirm')}
                confirmLabel={t('admin.editor.show_editor')}
                cancelLabel={t('action.confirm_cancel')}
                onConfirm={() => {
                    setAsking(false);
                    setAccepting(true);
                    setMode('editor');
                }}
                onCancel={() => setAsking(false)}
                testId={`${testId}-lose-dialog`}
            />
        </FormField>
    );
}

type EditorAreaProps = {
    id: string;
    label: string;
    /** Content to start with; what is typed since comes out of `onChange`. */
    value: string;
    accepting: boolean;
    locale: string;
    dark: boolean;
    /** Hint and error of the field, for assistive technology. */
    description: string;
    invalid: boolean;
    onChange: (value: string) => void;
    category: string;
    store: string;
    awaitingStore: boolean;
    onLoses: () => void;
    onUnavailable: () => void;
    testId: string;
};

/** Calls `act` once `element` is on the screen, or nearly; returns how to call it off. */
function whenShown(element: Element, act: () => void): () => void {
    if (typeof IntersectionObserver === 'undefined') {
        act();
        return () => {};
    }
    const observer = new IntersectionObserver(
        (entries) => {
            if (entries.some((entry) => entry.isIntersecting)) {
                observer.disconnect();
                act();
            }
        },
        { rootMargin: '200px' },
    );
    observer.observe(element);
    return () => observer.disconnect();
}

/**
 * The editor itself, loaded when it is first shown: the languages of a record have one each, and most are never opened.
 */
function EditorArea(props: EditorAreaProps) {
    const { id, label, value, locale, dark, description, invalid, category, store, testId } = props;
    const t = useT();
    const { i18n } = usePage<AdminSharedProps>().props;
    const mayBrowse = useCan('GET', useMediaBase());
    const area = useRef<HTMLDivElement>(null);
    const target = useRef<HTMLTextAreaElement>(null);
    const editor = useRef<Editor | null>(null);
    const [ready, setReady] = useState(false);
    /** Where the address of the picture being chosen goes. */
    const [picking, setPicking] = useState<{ done: (url: string) => void } | null>(null);
    // WHY a reference: the editor is made once, and must call what the page passes now.
    const latest = useRef(props);
    useEffect(() => {
        latest.current = props;
    });
    useEffect(() => {
        let gone = false;
        const start = async () => {
            // WHY loaded here: right after a change of language the page still waits for its texts, and the editor asks for
            // them only once.
            const [{ createEditor }, dictionary] = await Promise.all([
                import('./richEditor/setup'),
                i18n.url ? loadDictionary(i18n.url) : {},
            ]);
            if (gone || !target.current) {
                return;
            }
            // WHY not `value`: the editor before this one may just have handed over its last words.
            const original = latest.current.value;
            target.current.value = original;
            const created = await createEditor({
                target: target.current,
                original,
                label,
                language: locale,
                dark,
                t: (key, params) => translate(dictionary, key, params),
                onCreated: (made) => {
                    editor.current = made;
                },
                onReady: (_editor, html) => {
                    if (!latest.current.accepting && losesMarkup(original, html)) {
                        latest.current.onLoses();
                    } else {
                        setReady(true);
                    }
                },
                onEdit: (html) => latest.current.onChange(html),
                onPickImage: (done) => {
                    if (latest.current.awaitingStore) {
                        return translate(dictionary, 'admin.media.choose_store_first');
                    }
                    setPicking({ done });
                    return null;
                },
                mayBrowse,
            });
            if (!gone && !created) {
                latest.current.onUnavailable();
            }
        };
        const begin = () =>
            start().catch((error: unknown) => {
                console.error('The rich text editor could not be loaded', error);
                if (!gone) {
                    latest.current.onUnavailable();
                }
            });
        const callOff = area.current ? whenShown(area.current, () => void begin()) : () => {};
        return () => {
            gone = true;
            callOff();
            // WHY even one that is not ready: left behind, it would keep the next editor of this field from starting.
            editor.current?.remove();
            editor.current = null;
        };
        // WHY once: a new content or language comes with a new key, and so a new component.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    useEffect(() => {
        const body = ready ? editor.current?.getBody() : null;
        body?.setAttribute('aria-description', description);
        body?.setAttribute('aria-invalid', String(invalid));
    }, [ready, description, invalid]);
    return (
        <div ref={area} data-testid={`${testId}-editor`} data-ready={ready}>
            {ready ? null : (
                <p role="status" className="text-sm text-gray-500 dark:text-gray-400">
                    {t('admin.editor.loading')}
                </p>
            )}
            {/* WHY read-only: what is typed before the editor is there would look saved without being so. */}
            <textarea
                ref={target}
                id={id}
                defaultValue={value}
                rows={12}
                readOnly
                tabIndex={-1}
                // A click on the label of the field arrives here.
                onClick={() => editor.current?.focus()}
                className="block w-full opacity-0"
                aria-label={label}
            />
            {picking ? (
                <MediaDialog
                    title={t('action.choose_image')}
                    category={category}
                    store={store}
                    onPick={(url) => {
                        picking.done(url);
                        setPicking(null);
                    }}
                    onClose={() => setPicking(null)}
                    testId={`${testId}-library`}
                />
            ) : null}
        </div>
    );
}
