/**
 * Browser of one category of the media library (US-admin-shell-media-manager): folders, search, upload, rename and
 * delete. The screen shows it on its own; the picker of a form shows it in a dialog.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-media-manager
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-media-manager
 * @aidlc-story US-UI-004
 * @aidlc-adr ADR-admin-shell-media-manager
 */

import { usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { useCan } from '../../lib/can';
import { useT } from '../../lib/i18n';
import { below, crumbs, type MediaFile } from '../../lib/media';
import { adminUrl, type AdminSharedProps } from '../../lib/types';
import { Button } from '../Button';
import { ConfirmDialog } from '../ConfirmDialog';
import { Input } from '../fields';
import { MediaGrid } from './MediaGrid';
import { useMediaFolder } from './useMediaFolder';

/** What the administrator is asked about: a new folder, a new name, or a deletion. */
type Question =
    | { kind: 'folder'; text: string }
    | { kind: 'rename'; file: MediaFile; text: string }
    | { kind: 'delete-file'; name: string }
    | { kind: 'delete-folder'; name: string };

type MediaBrowserProps = {
    category: string;
    /** Store of the record being edited; empty for the shared part. */
    store?: string;
    onPick?: (url: string) => void;
    testId: string;
};

/** Address of the media library, from the shared admin prefix. */
export function useMediaBase(): string {
    return adminUrl('/uploads', usePage<AdminSharedProps>().props.app.adminPrefix);
}

/** The browser. */
export function MediaBrowser({ category, store = '', onPick, testId }: MediaBrowserProps) {
    const t = useT();
    const base = useMediaBase();
    const canWrite = useCan('POST', `${base}/file`);
    const media = useMediaFolder(base, category, store);
    const picker = useRef<HTMLInputElement>(null);
    const [question, setQuestion] = useState<Question | null>(null);
    const [busy, setBusy] = useState(false);
    const closed = useRef(false);
    useEffect(() => {
        closed.current = false;
        return () => {
            closed.current = true;
        };
    }, []);
    const listing = media.shown?.listing;
    const empty = listing !== undefined && listing.files.length === 0 && listing.folders.length === 0;

    const send = async (files: FileList | null) => {
        const chosen = Array.from(files ?? []);
        if (picker.current) {
            // WHY: choosing the same file again must count as a change.
            picker.current.value = '';
        }
        if (chosen.length === 0) {
            return;
        }
        const url = await media.upload(chosen);
        // WHY only one: uploading a single picture for a form means wanting that picture — unless the library was closed
        // while the file was on its way.
        if (onPick && chosen.length === 1 && url && !closed.current) {
            onPick(url);
        }
    };

    const answer = async () => {
        if (!question) {
            return;
        }
        setBusy(true);
        const done = await (question.kind === 'folder'
            ? media.change('folder', { name: question.text })
            : question.kind === 'rename'
              ? media.change('file/rename', { name: question.file.name, new_name: question.text })
              : media.change(question.kind === 'delete-file' ? 'file/delete' : 'folder/delete', {
                    name: question.name,
                }));
        setBusy(false);
        if (done || question.kind.startsWith('delete')) {
            setQuestion(null);
        }
    };

    return (
        <div className="space-y-4" data-testid={testId}>
            <div className="flex flex-wrap items-center gap-2">
                <Trail folder={media.folder} onOpen={media.open} testId={testId} />
                <div className="ml-auto flex flex-wrap items-center gap-2">
                    <input
                        type="search"
                        value={media.search}
                        onChange={(event) => media.setSearch(event.target.value)}
                        placeholder={t('action.search')}
                        aria-label={t('action.search')}
                        className="w-40 rounded-md border border-field bg-white px-3 py-2 text-sm dark:border-gray-500 dark:bg-gray-900"
                        data-testid={`${testId}-search`}
                    />
                    {canWrite ? (
                        <>
                            <Button
                                variant="secondary"
                                onClick={() => setQuestion({ kind: 'folder', text: '' })}
                                testId={`${testId}-new-folder`}
                            >
                                {t('admin.media.new_folder')}
                            </Button>
                            <Button
                                busy={media.progress !== null}
                                onClick={() => picker.current?.click()}
                                testId={`${testId}-upload`}
                            >
                                {media.progress
                                    ? t('admin.media.uploading', {
                                          done: media.progress.done + 1,
                                          total: media.progress.total,
                                      })
                                    : t('admin.media.upload')}
                            </Button>
                            <input
                                ref={picker}
                                type="file"
                                multiple
                                hidden
                                accept={media.shown?.accept}
                                onChange={(event) => void send(event.target.files)}
                                data-testid={`${testId}-upload-input`}
                            />
                        </>
                    ) : null}
                </div>
            </div>
            {question?.kind === 'folder' || question?.kind === 'rename' ? (
                <NameLine
                    label={t(question.kind === 'folder' ? 'admin.media.folder_name' : 'admin.media.new_name')}
                    hint={question.kind === 'rename' ? t('admin.media.rename_warning') : null}
                    value={question.text}
                    busy={busy}
                    onChange={(text) => setQuestion({ ...question, text })}
                    onSave={() => void answer()}
                    onCancel={() => setQuestion(null)}
                    testId={`${testId}-name`}
                />
            ) : null}
            {media.errors.length > 0 ? (
                <ul
                    role="alert"
                    className="space-y-1 text-sm text-red-600 dark:text-red-400"
                    data-testid={`${testId}-errors`}
                >
                    {media.errors.map((message, index) => (
                        <li key={index}>{message}</li>
                    ))}
                </ul>
            ) : null}
            {listing?.truncated ? (
                <p className="text-sm text-amber-700 dark:text-amber-400">{t('admin.media.truncated')}</p>
            ) : null}
            {/* WHY inert: until the folder asked for arrives, a click would act on the files of the one before. */}
            <div
                aria-busy={media.loading}
                inert={!media.settled}
                className={media.loading && listing ? 'opacity-60' : undefined}
            >
                {listing && !empty ? (
                    <MediaGrid
                        folders={listing.folders}
                        files={listing.files}
                        canWrite={canWrite}
                        onOpen={(name) => media.open(below(media.folder, name))}
                        onPick={onPick ? (file) => file.url && onPick(file.url) : undefined}
                        onRename={(file) =>
                            setQuestion({ kind: 'rename', file, text: file.name.replace(/\.[^.]*$/, '') })
                        }
                        onDelete={(file) => setQuestion({ kind: 'delete-file', name: file.name })}
                        onDeleteFolder={(name) => setQuestion({ kind: 'delete-folder', name })}
                        testId={`${testId}-grid`}
                    />
                ) : null}
                {empty && !media.loading ? (
                    <p
                        className="py-10 text-center text-sm text-gray-500 dark:text-gray-400"
                        data-testid={`${testId}-empty`}
                    >
                        {t(media.search ? 'admin.media.none_found' : 'admin.media.empty')}
                    </p>
                ) : null}
            </div>
            {listing && listing.pages > 1 ? (
                <nav className="flex items-center justify-center gap-3 text-sm" aria-label={t('admin.pagination')}>
                    <Button
                        variant="secondary"
                        disabled={listing.page <= 1}
                        aria-label={t('admin.previous_page')}
                        onClick={() => media.setPage(listing.page - 1)}
                        testId={`${testId}-previous`}
                    >
                        ‹
                    </Button>
                    <span>
                        {listing.page} / {listing.pages}
                    </span>
                    <Button
                        variant="secondary"
                        disabled={listing.page >= listing.pages}
                        aria-label={t('admin.next_page')}
                        onClick={() => media.setPage(listing.page + 1)}
                        testId={`${testId}-next`}
                    >
                        ›
                    </Button>
                </nav>
            ) : null}
            <ConfirmDialog
                open={question?.kind === 'delete-file' || question?.kind === 'delete-folder'}
                message={
                    question?.kind === 'delete-file'
                        ? t('admin.media.delete_file_confirm', { name: question.name })
                        : question?.kind === 'delete-folder'
                          ? t('admin.media.delete_folder_confirm', { name: question.name })
                          : ''
                }
                confirmLabel={t('action.delete')}
                cancelLabel={t('action.confirm_cancel')}
                busy={busy}
                onConfirm={() => void answer()}
                onCancel={() => setQuestion(null)}
                testId={`${testId}-confirm`}
            />
        </div>
    );
}

/** Way back up to the top of the category. */
function Trail({ folder, onOpen, testId }: { folder: string; onOpen: (folder: string) => void; testId: string }) {
    const t = useT();
    const step = 'min-h-6 rounded px-1 text-brand-600 hover:underline dark:text-brand-400';
    return (
        <nav aria-label={t('admin.media.folders')} className="flex flex-wrap items-center text-sm">
            <button type="button" className={step} onClick={() => onOpen('')} data-testid={`${testId}-top`}>
                {t('admin.media.all_files')}
            </button>
            {crumbs(folder).map((crumb) => (
                <span key={crumb.folder}>
                    <span aria-hidden="true"> / </span>
                    <button type="button" className={step} onClick={() => onOpen(crumb.folder)}>
                        {crumb.name}
                    </button>
                </span>
            ))}
        </nav>
    );
}

type NameLineProps = {
    label: string;
    hint: string | null;
    value: string;
    busy: boolean;
    onChange: (value: string) => void;
    onSave: () => void;
    onCancel: () => void;
    testId: string;
};

/**
 * One line to type a name in. It is no `<form>`: inside the picker it would sit in the form of the record, whose own
 * submit handler would then run.
 */
function NameLine({ label, hint, value, busy, onChange, onSave, onCancel, testId }: NameLineProps) {
    const t = useT();
    return (
        <div className="space-y-1 rounded-md border border-gray-200 p-3 dark:border-gray-700">
            <label htmlFor={testId} className="block text-sm font-medium">
                {label}
            </label>
            <div className="flex flex-wrap items-center gap-2">
                <div className="min-w-48 flex-1">
                    <Input
                        id={testId}
                        value={value}
                        maxLength={100}
                        autoFocus
                        onChange={onChange}
                        onKeyDown={(event) => {
                            // WHY isComposing: Enter also ends a word typed with a Japanese or Vietnamese input method.
                            if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                                event.preventDefault();
                                if (!busy && value.trim() !== '') {
                                    onSave();
                                }
                            }
                        }}
                        testId={testId}
                    />
                </div>
                <Button busy={busy} disabled={value.trim() === ''} onClick={onSave} testId={`${testId}-save`}>
                    {t('action.save')}
                </Button>
                <Button variant="ghost" onClick={onCancel} testId={`${testId}-cancel`}>
                    {t('action.confirm_cancel')}
                </Button>
            </div>
            {hint ? <p className="text-xs text-gray-500 dark:text-gray-400">{hint}</p> : null}
        </div>
    );
}
