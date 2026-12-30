/**
 * Image or file of a record (US-UI-004): its address, a preview, and the media library to choose or upload one. What is
 * posted is the address alone, so the server's rules for the field stay the only ones that count; an address can still
 * be typed.
 *
 * AI-DLC: unit admin-shell · story US-UI-004
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-004
 * @aidlc-story US-admin-shell-media-manager
 * @aidlc-story US-admin-lfm-working-dir
 * @aidlc-adr ADR-admin-shell-media-manager
 */

import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useCan } from '../lib/can';
import { useT } from '../lib/i18n';
import { inLibrary, previewable } from '../lib/media';
import { Button } from './Button';
import { describedBy, FormField, Input } from './fields';
import { MediaBrowser, useMediaBase } from './media/MediaBrowser';

type MediaPickerProps = {
    id: string;
    label: string;
    value: string;
    /** Category of the library the field takes its files from. */
    category: string;
    /** Store of the record; empty for the shared part. */
    store?: string;
    /** The record's store is still to be chosen, and with it the folder. */
    awaitingStore?: boolean;
    hint?: string | null;
    placeholder?: string;
    error?: string;
    maxLength?: number;
    /** Shows the whole picture in the preview instead of filling the square, for wide ones such as a logo. */
    wholePreview?: boolean;
    disabled?: boolean;
    onChange: (value: string) => void;
    testId: string;
};

/** The field. */
export function MediaPicker({
    id,
    label,
    value,
    category,
    store = '',
    awaitingStore = false,
    hint,
    placeholder,
    error,
    maxLength = 255,
    wholePreview = false,
    disabled,
    onChange,
    testId,
}: MediaPickerProps) {
    const t = useT();
    const [open, setOpen] = useState(false);
    const mayBrowse = useCan('GET', useMediaBase());
    const chosenFor = useRef(store);
    useEffect(() => {
        if (chosenFor.current !== store) {
            chosenFor.current = store;
            // WHY: a file of one store may not be used by another, so choosing another store drops it.
            if (inLibrary(value)) {
                onChange('');
            }
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [store]);
    return (
        <FormField id={id} label={label} hint={hint} error={error} testId={testId}>
            <div className="flex flex-wrap items-center gap-3">
                <div className="min-w-40 flex-1">
                    <Input
                        id={id}
                        value={value}
                        maxLength={maxLength}
                        placeholder={placeholder}
                        disabled={disabled}
                        invalid={Boolean(error)}
                        describedById={describedBy(id, hint, error)}
                        onChange={onChange}
                        testId={testId}
                    />
                </div>
                {previewable(value) ? (
                    <img
                        src={value.trim()}
                        alt=""
                        className={`size-20 shrink-0 rounded border border-gray-200 dark:border-gray-700 ${wholePreview ? 'object-contain' : 'object-cover'}`}
                        data-testid={`${testId}-preview`}
                    />
                ) : null}
                {mayBrowse && !disabled ? (
                    <Button
                        variant="secondary"
                        className="shrink-0"
                        onClick={() => setOpen(true)}
                        disabled={awaitingStore}
                        title={awaitingStore ? t('admin.media.choose_store_first') : undefined}
                        aria-haspopup="dialog"
                        testId={`${testId}-choose`}
                    >
                        {t('action.choose_image')}
                    </Button>
                ) : null}
            </div>
            {open ? (
                <MediaDialog
                    title={label}
                    category={category}
                    store={store}
                    onPick={(url) => {
                        onChange(url);
                        setOpen(false);
                    }}
                    onClose={() => setOpen(false)}
                    testId={`${testId}-library`}
                />
            ) : null}
        </FormField>
    );
}

type MediaDialogProps = {
    title: string;
    category: string;
    store?: string;
    onPick: (url: string) => void;
    onClose: () => void;
    testId: string;
};

/** The media library over the page. It is placed outside the form, so that Enter in it never submits the record. */
export function MediaDialog({ title, category, store, onPick, onClose, testId }: MediaDialogProps) {
    const t = useT();
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => {
        dialog.current?.showModal?.();
    }, []);
    // WHY close first: a dialog that is only removed does not give the focus back to the button that opened it.
    const leave = (then: () => void) => {
        dialog.current?.close?.();
        then();
    };
    return createPortal(
        <dialog
            ref={dialog}
            onCancel={(event) => {
                // WHY: closing a file dialog or a question inside also sends `cancel` up to here.
                if (event.target === dialog.current) {
                    event.preventDefault();
                    leave(onClose);
                }
            }}
            aria-labelledby={`${testId}-title`}
            className="m-auto max-h-[90vh] w-[min(64rem,95vw)] overflow-y-auto rounded-lg bg-white p-6 shadow-xl backdrop:bg-black/40 dark:bg-gray-800 dark:text-gray-100"
            data-testid={testId}
        >
            <div className="mb-4 flex items-center justify-between gap-4">
                <h2 id={`${testId}-title`} className="text-lg font-semibold">
                    {title}
                </h2>
                <Button variant="ghost" onClick={() => leave(onClose)} testId={`${testId}-close`}>
                    {t('admin.close')}
                </Button>
            </div>
            <MediaBrowser
                category={category}
                store={store}
                onPick={(url) => leave(() => onPick(url))}
                testId={`${testId}-browser`}
            />
        </dialog>,
        document.body,
    );
}
